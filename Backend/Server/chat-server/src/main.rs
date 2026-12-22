/**
 * The chat service.
 *
 * Messages live in Postgres and access is decided there by RLS: a caller sees a message when
 * they sent it or are one of its recipients. This process adds what a database cannot: the REST
 * API the browser writes through, a WebSocket that carries new messages to whoever is online,
 * and files on disk whose names are UUID v7s.
 *
 * Authentication is the identity service's HttpOnly cookie, through the shared `Jot`, exactly
 * as the memo, user administration and videocall services read it. Opening the chat needs the
 * `chat` role; the role is in the token, so the check costs a vector lookup.
 */
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{State, ws::Utf8Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router, middleware};
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use lib_axum_organizator::postgres::{HasPool, make_database_pool};
use lib_axum_organizator::security::check_security::{JwtStatus, check_jwt_header, create_security_cookie};
use lib_axum_organizator::security::jot::{Jot, User};
use mimalloc::MiMalloc;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

mod api;
mod db;
mod email;
mod error;
mod hub;
mod push;
mod settings;
mod store;

use error::ChatError;
use hub::Hub;
use settings::Settings;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

/// SDP and chat frames are small; a larger one is a client sending something this protocol does
/// not have.
const PING_SECONDS: u64 = 25;
const PUBLIC_KEY_RETRY_START: Duration = Duration::from_secs(1);
const PUBLIC_KEY_RETRY_MAX: Duration = Duration::from_secs(30);

pub struct AppState {
    pub settings: Settings,
    pub pool: deadpool_postgres::Pool,
    pub jot: Jot,
    pub hub: Hub,
    /// The VAPID key pair, when the push tables exist. `None` means Web Push is unavailable and
    /// the page's own notifications remain the only browser delivery.
    pub push_keys: Option<push::VapidKeys>,
}

impl HasPool for AppState {
    fn pool(&self) -> &deadpool_postgres::Pool {
        &self.pool
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let settings = Settings::new();
    info!("Starting chat service on {}", settings.api_ip());
    info!(
        "Chat settings: max_message_chars={} max_attachment_bytes={} max_recipients={} media={}",
        settings.chat.max_message_chars,
        settings.chat.max_attachment_bytes,
        settings.chat.max_recipients,
        settings.file_storage.path
    );
    if settings.email.enabled {
        info!(
            "Email notifications go through {}:{} as {}",
            settings.email.smtp_host, settings.email.smtp_port, settings.email.from_address
        );
    } else {
        info!("Email notifications are disabled");
    }

    if let Err(error) = tokio::fs::create_dir_all(&settings.file_storage.path).await {
        panic!(
            "Could not create the attachment directory {}: {error}",
            settings.file_storage.path
        );
    }

    let pool = make_database_pool(settings.postgres.clone()).await;
    let jot = load_jot(&settings).await;
    let push_keys = match push::load_or_create_keys(&pool, &settings.push.subject).await {
        Ok(keys) => {
            info!("Web Push is ready; the public key is {}", keys.public_key);
            Some(keys)
        }
        Err(error) => {
            warn!("Web Push is disabled: {error}");
            None
        }
    };
    let state = Arc::new(AppState {
        settings,
        pool,
        jot,
        hub: Hub::default(),
        push_keys,
    });

    let protected = Router::new()
        .route("/messages", get(api::list_messages).post(api::create_message))
        .route("/messages/read", post(api::mark_read))
        .route(
            "/messages/{id}",
            get(api::get_message)
                .put(api::edit_message)
                .delete(api::delete_message),
        )
        .route("/messages/{id}/reactions", post(api::add_reaction))
        .route(
            "/messages/{id}/reactions/{emoji}",
            delete(api::remove_reaction),
        )
        .route(
            "/messages/{id}/attachments",
            post(api::upload_attachment),
        )
        .route("/media/{id}", get(api::get_media))
        .route("/contacts", get(api::contacts))
        .route("/contacts/{name}/favourite", put(api::set_favourite))
        .route("/push/key", get(api::push_key))
        .route(
            "/push/subscription",
            put(api::push_subscribe).delete(api::push_unsubscribe),
        )
        .route(
            "/preferences",
            get(api::get_preferences).put(api::put_preferences),
        )
        .route("/mute", put(api::put_mute).delete(api::delete_mute))
        .route("/ws", get(ws_handler))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));

    let app = Router::new()
        .route("/health", get(health))
        .merge(protected)
        .layer(axum::extract::DefaultBodyLimit::max(
            state.settings.chat.max_attachment_bytes + 1024 * 1024,
        ))
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind(state.settings.api_ip())
        .await
        .expect("Could not bind the chat API address");
    info!("Listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}

/// Load the identity service's public key, waiting for it if the two services are starting at
/// the same time. A deployment without a URL generates a local keypair, as the videocall service
/// does, which is useful only for development.
async fn load_jot(settings: &Settings) -> Jot {
    let Some(url) = settings.security.public_key_url.as_deref() else {
        return Jot::new(&settings.security)
            .await
            .expect("Could not generate the identity keypair");
    };

    let mut delay = PUBLIC_KEY_RETRY_START;
    loop {
        match Jot::new(&settings.security).await {
            Ok(jot) => return jot,
            Err(error) => {
                warn!(
                    "Could not load the identity public key from {url}: {error:?}; retrying in {}s",
                    delay.as_secs()
                );
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(PUBLIC_KEY_RETRY_MAX);
            }
        }
    }
}

async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "connections": state.hub.connections(),
    }))
}

/// The browser sends its origin on the WebSocket handshake. With a configured list only those
/// origins may connect; an empty list is for local development.
fn origin_allowed(headers: &HeaderMap, allowed: &[String]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|origin| allowed.iter().any(|allowed| allowed == origin))
}

/// The identity cookie or bearer token, checked for the whole API. A token in its grace period
/// is refreshed, and the new cookie is set on the way out, the same way the memo API does it.
async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut request: axum::extract::Request,
    next: middleware::Next,
) -> Result<Response, StatusCode> {
    let refreshed = match check_jwt_header(&mut request, &state.jot) {
        JwtStatus::Ok => None,
        JwtStatus::Grace { token, long_term } => Some((token, long_term)),
        JwtStatus::Expired | JwtStatus::Invalid | JwtStatus::NotFound => {
            return Err(StatusCode::UNAUTHORIZED);
        }
        JwtStatus::Error(error) => {
            error!("Could not refresh the session token: {error}");
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };

    let mut response = next.run(request).await;
    if let Some((token, long_term)) = refreshed {
        let cookie = create_security_cookie(&token, state.jot.cookie_age(long_term));
        if let Ok(header) = HeaderValue::from_str(&cookie) {
            response.headers_mut().insert(header::SET_COOKIE, header);
        }
        if let Ok(header) = HeaderValue::from_str(&format!("Bearer {token}")) {
            response
                .headers_mut()
                .insert(header::AUTHORIZATION, header);
        }
    }
    Ok(response)
}

/// The chat role, in the token. A signed-in visitor without it is told so rather than shown an
/// empty screen.
pub fn require_chat(user: &User) -> Result<(), ChatError> {
    if user.has_role("chat") {
        Ok(())
    } else {
        Err(ChatError::forbidden(
            "The chat role is required to use the chat.",
        ))
    }
}

async fn ws_handler(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(error) = require_chat(&user) {
        return error.into_response();
    }
    if !origin_allowed(&headers, &state.settings.allowed_origins) {
        warn!("Refused a chat WebSocket from an origin that is not allowed");
        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    }
    let name = user.id().to_string();
    info!("Chat WebSocket opened for {name}");
    ws.max_message_size(64 * 1024)
        .on_upgrade(move |socket| handle_socket(socket, state, name))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>, user_name: String) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let connection_id = state.hub.add(&user_name, tx.clone());

    let _ = tx.send(json!({
        "type": "ready",
        "user": { "name": user_name },
    }));

    let mut ping = tokio::time::interval(Duration::from_secs(PING_SECONDS));
    loop {
        tokio::select! {
            incoming = receiver.next() => match incoming {
                Some(Ok(message)) => {
                    // Any frame, including the pong a browser sends by itself, is proof the
                    // client is still there. Email suppression depends on this staying fresh.
                    state.hub.touch(&user_name, connection_id);
                    match message {
                        Message::Text(text) => {
                            handle_client_text(
                                &text,
                                &mut sender,
                                &state.hub,
                                &user_name,
                                connection_id,
                            )
                            .await
                        }
                        Message::Ping(payload) => {
                            if sender.send(Message::Pong(payload)).await.is_err() {
                                break;
                            }
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                Some(Err(error)) => {
                    debug!("Chat socket error: {error}");
                    break;
                }
                None => break,
            },
            outbound = rx.recv() => match outbound {
                Some(event) => {
                    if send_event(&mut sender, &event).await.is_err() {
                        break;
                    }
                }
                None => break,
            },
            _ = ping.tick() => {
                if sender.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }

    state.hub.remove(&user_name, connection_id);
    debug!("Chat WebSocket closed for {user_name}");
}

/// The client socket carries no writes: messages go through the REST API, which can answer with
/// a status the page can show. Two frames are read here: `ping`, answered so a broken connection
/// is noticed before the browser's own timeout, and `presence`, which says whether the page is
/// on screen and therefore whether a push notification is needed.
async fn handle_client_text(
    text: &Utf8Bytes,
    sender: &mut SplitSink<WebSocket, Message>,
    hub: &Hub,
    user_name: &str,
    connection_id: Uuid,
) {
    let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else {
        return;
    };
    match value.get("type").and_then(Value::as_str) {
        Some("ping") => {
            let _ = send_event(sender, &json!({ "type": "pong" })).await;
        }
        Some("presence") => {
            let visible = value
                .get("visible")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            hub.set_visible(user_name, connection_id, visible);
        }
        _ => {}
    }
}

async fn send_event(sender: &mut SplitSink<WebSocket, Message>, event: &Value) -> Result<(), axum::Error> {
    let text = serde_json::to_string(event)
        .map_err(|error| {
            warn!("Could not serialize a chat event: {error}");
            axum::Error::new(error)
        })?;
    sender.send(Message::Text(text.into())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_without_the_chat_role_is_refused() {
        let user = User::new("bob", vec!["photo"]);
        assert!(require_chat(&user).is_err());
    }

    #[test]
    fn a_user_with_the_chat_role_is_allowed() {
        let user = User::new("bob", vec!["chat", "photo"]);
        assert!(require_chat(&user).is_ok());
    }
}
