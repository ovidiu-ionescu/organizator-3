//! The HTTP API: history, sends, edits, receipts, reactions, attachments and preferences.
//!
//! Every handler asks the same two questions — does this user hold the chat role, and what does
//! the database's RLS allow — and answers with the message as that user may see it. Real-time
//! copies go out through the hub after the transaction commits.

use std::path::Path;
use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::{Multipart, Path as UrlPath, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use lib_axum_organizator::postgres::DbConn;
use lib_axum_organizator::security::jot::User;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::email;
use crate::error::ChatError;
use crate::push;
use crate::require_chat;
use crate::settings::ChatSettings;
use crate::store::{self, AttachmentInput, ChatMessage, EmailTarget, MessageFilters, PushTarget};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQuery {
    with: Option<String>,
    sender: Option<String>,
    recipient: Option<String>,
    from: Option<String>,
    to: Option<String>,
    q: Option<String>,
    before_id: Option<i32>,
}

pub async fn list_messages(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Query(query): Query<HistoryQuery>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let filters = MessageFilters {
        sender: query.sender,
        recipient: query.recipient,
        with: query.with,
        from: query.from.filter(|value| !value.trim().is_empty()),
        to: query.to.filter(|value| !value.trim().is_empty()),
        q: query.q.filter(|value| !value.trim().is_empty()),
        before_id: query.before_id,
        limit: state.settings.chat.history_limit,
    };
    let messages = store::history(&client, user.id(), &filters).await?;
    Ok(Json(json!({ "messages": messages })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMessageForm {
    #[serde(default)]
    pub body: String,
    pub recipients: Vec<String>,
    #[serde(default)]
    pub reply_to_id: Option<i32>,
}

pub async fn create_message(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Json(form): Json<CreateMessageForm>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    check_body(&state.settings.chat, &form.body)?;
    check_recipients(&state.settings.chat, &form.recipients)?;
    if form.reply_to_id.is_some_and(|id| id <= 0) {
        return Err(ChatError::bad_request("the reply target is not a message id"));
    }

    let created = store::create(
        &client,
        user.id(),
        &form.body,
        &form.recipients,
        form.reply_to_id,
    )
    .await?;

    broadcast_message(&state, &created.message, &created.participants);
    notify_recipients(&state, &created.message, &created.participants);
    send_emails(&state, &created.emails);
    send_push_notifications(&state, &created.message, &created.push);

    Ok((
        StatusCode::CREATED,
        Json(created.message.for_viewer(user.id())),
    )
        .into_response())
}

/// One message the caller may read, used by a reply quote to reach its original even when the
/// original is not in the page that is loaded.
pub async fn get_message(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(id): UrlPath<i32>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let message = store::message(&client, user.id(), id).await?;
    Ok(Json(message).into_response())
}

#[derive(Debug, Deserialize)]
pub struct EditMessageForm {
    pub body: String,
}

pub async fn edit_message(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(id): UrlPath<i32>,
    Json(form): Json<EditMessageForm>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    check_body(&state.settings.chat, &form.body)?;
    let updated = store::edit_body(&client, user.id(), id, &form.body).await?;
    broadcast_message(&state, &updated.message, &updated.participants);
    Ok(Json(updated.message.for_viewer(user.id())).into_response())
}

pub async fn delete_message(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(id): UrlPath<i32>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let updated = store::soft_delete(&client, user.id(), id).await?;
    broadcast_message(&state, &updated.message, &updated.participants);
    Ok(Json(updated.message.for_viewer(user.id())).into_response())
}

#[derive(Debug, Deserialize)]
pub struct ReadForm {
    pub ids: Vec<i32>,
}

pub async fn mark_read(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Json(form): Json<ReadForm>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    if form.ids.len() > 200 {
        return Err(ChatError::bad_request(
            "no more than 200 messages can be marked read at once",
        ));
    }
    let updated = store::mark_read(&client, user.id(), &form.ids).await?;
    for message in &updated {
        broadcast_message(&state, &message.message, &message.participants);
    }
    Ok(Json(json!({ "updated": updated.len() })).into_response())
}

#[derive(Debug, Deserialize)]
pub struct ReactionForm {
    pub emoji: String,
}

pub async fn add_reaction(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(id): UrlPath<i32>,
    Json(form): Json<ReactionForm>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    check_emoji(&form.emoji)?;
    let updated = store::add_reaction(&client, user.id(), id, &form.emoji).await?;
    broadcast_message(&state, &updated.message, &updated.participants);
    Ok(Json(updated.message.for_viewer(user.id())).into_response())
}

pub async fn remove_reaction(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath((id, emoji)): UrlPath<(i32, String)>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    check_emoji(&emoji)?;
    let updated = store::remove_reaction(&client, user.id(), id, &emoji).await?;
    broadcast_message(&state, &updated.message, &updated.participants);
    Ok(Json(updated.message.for_viewer(user.id())).into_response())
}

pub async fn upload_attachment(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(id): UrlPath<i32>,
    mut multipart: Multipart,
) -> Result<Response, ChatError> {
    require_chat(&user)?;

    while let Some(field) = multipart.next_field().await? {
        if field.name() != Some("file") {
            continue;
        }
        let original = field.file_name().unwrap_or("file").to_string();
        let declared_type = field.content_type().map(str::to_string);
        let bytes = field.bytes().await?;
        if bytes.len() > state.settings.chat.max_attachment_bytes {
            return Err(ChatError::PayloadTooLarge(format!(
                "an attachment may be at most {} bytes",
                state.settings.chat.max_attachment_bytes
            )));
        }

        let filename = safe_filename(&original);
        let extension = extension_of(&filename);
        let mime_type = declared_type
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| guessed_mime(&extension));
        let attachment_id = Uuid::now_v7();
        let storage_name = storage_name(attachment_id, &extension);
        let path = Path::new(&state.settings.file_storage.path).join(&storage_name);

        tokio::fs::create_dir_all(&state.settings.file_storage.path).await?;
        tokio::fs::write(&path, &bytes).await?;

        let input = AttachmentInput {
            id: attachment_id,
            filename,
            mime_type,
            size_bytes: bytes.len() as i64,
            extension,
        };
        match store::add_attachment(&client, user.id(), id, input).await {
            Ok(updated) => {
                broadcast_message(&state, &updated.message, &updated.participants);
                return Ok((
                    StatusCode::CREATED,
                    Json(updated.message.for_viewer(user.id())),
                )
                    .into_response());
            }
            Err(error) => {
                // The row did not commit, so the file must not stay behind either.
                let _ = tokio::fs::remove_file(&path).await;
                return Err(error);
            }
        }
    }

    Err(ChatError::bad_request(
        "the upload did not contain a file field",
    ))
}

pub async fn get_media(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let id = Uuid::parse_str(&id)
        .map_err(|_| ChatError::bad_request("an attachment id is a UUID"))?;
    let record = store::media(&client, user.id(), id).await?;

    let path = Path::new(&state.settings.file_storage.path)
        .join(storage_name(id, &record.extension));
    let bytes = tokio::fs::read(&path).await.map_err(|error| {
        tracing::error!(
            "attachment {} is listed but {} could not be read: {error}",
            id,
            path.display()
        );
        ChatError::not_found("that attachment is not there")
    })?;

    // Only the raster types are rendered inline. An SVG can carry script, and it would run in
    // this origin if a recipient followed the link; anything the browser might interpret is sent
    // as a download instead. `nosniff` stops a mislabelled file from being treated as HTML.
    let disposition = if inline_safe(&record.mime_type) {
        "inline"
    } else {
        "attachment"
    };
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&record.mime_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&record.size_bytes.to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("0")),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&content_disposition(disposition, &record.filename))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    Ok(response)
}

pub async fn contacts(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let contacts = store::contacts(&client, user.id()).await?;
    Ok(Json(json!({ "contacts": contacts })).into_response())
}

#[derive(Debug, Deserialize)]
pub struct PushSubscriptionForm {
    endpoint: String,
    keys: PushKeysForm,
}

#[derive(Debug, Deserialize)]
pub struct PushKeysForm {
    p256dh: String,
    auth: String,
}

#[derive(Debug, Deserialize)]
pub struct PushUnsubscribeForm {
    endpoint: String,
}

/// The key a browser needs before it can create a subscription.
pub async fn push_key(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
) -> Result<Json<Value>, ChatError> {
    require_chat(&user)?;
    let keys = state
        .push_keys
        .as_ref()
        .ok_or_else(|| ChatError::Internal("push notifications are not configured".to_string()))?;
    Ok(Json(json!({ "publicKey": keys.public_key })))
}

/// Remember the browser's subscription. Refreshing the keys of an endpoint already owned by
/// this reader is allowed; an endpoint owned by somebody else is left alone.
pub async fn push_subscribe(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Json(form): Json<PushSubscriptionForm>,
) -> Result<StatusCode, ChatError> {
    require_chat(&user)?;
    if !form.endpoint.starts_with("https://") || form.endpoint.len() > 2048 {
        return Err(ChatError::bad_request("the push endpoint is not usable"));
    }
    if form.keys.p256dh.is_empty()
        || form.keys.p256dh.len() > 256
        || form.keys.auth.is_empty()
        || form.keys.auth.len() > 128
    {
        return Err(ChatError::bad_request("the push keys are not usable"));
    }
    store::save_push_subscription(
        &client,
        user.id(),
        &form.endpoint,
        &form.keys.p256dh,
        &form.keys.auth,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Forget the reader's own subscription after its browser unsubscribed.
pub async fn push_unsubscribe(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Json(form): Json<PushUnsubscribeForm>,
) -> Result<StatusCode, ChatError> {
    require_chat(&user)?;
    store::remove_push_subscription(&client, user.id(), &form.endpoint).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct FavouriteForm {
    favourite: bool,
}

pub async fn set_favourite(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    UrlPath(name): UrlPath<String>,
    Json(form): Json<FavouriteForm>,
) -> Result<StatusCode, ChatError> {
    require_chat(&user)?;
    store::set_favourite(&client, user.id(), &name, form.favourite).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_preferences(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let preferences = store::preferences(&client, user.id()).await?;
    Ok(Json(preferences).into_response())
}

#[derive(Debug, Deserialize)]
pub struct PreferencesForm {
    pub method: String,
    pub frequency: String,
    pub email: Option<String>,
}

pub async fn put_preferences(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Json(form): Json<PreferencesForm>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    if !matches!(form.method.as_str(), "none" | "web" | "email") {
        return Err(ChatError::bad_request(
            "the notification method is none, web or email",
        ));
    }
    if !matches!(form.frequency.as_str(), "instant" | "off") {
        return Err(ChatError::bad_request(
            "the notification frequency is instant or off",
        ));
    }
    let email_address = form
        .email
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if form.method == "email"
        && email_address
            .as_deref()
            .is_none_or(|value| !value.contains('@'))
    {
        return Err(ChatError::bad_request(
            "email notifications need a valid email address",
        ));
    }

    let preferences = store::NotificationPreferences {
        method: form.method,
        frequency: form.frequency,
        email: email_address,
        muted_until: None,
    };
    let saved = store::save_preferences(&client, user.id(), &preferences).await?;
    Ok(Json(saved).into_response())
}

#[derive(Debug, Deserialize)]
pub struct MuteForm {
    /// Minutes to add: the initial mute defaults to 60 in the page, and asking again while
    /// muted extends the existing end.
    pub minutes: i64,
}

const MAX_MUTE_MINUTES: i64 = 365 * 24 * 60;

pub async fn put_mute(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
    Json(form): Json<MuteForm>,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    if !(1..=MAX_MUTE_MINUTES).contains(&form.minutes) {
        return Err(ChatError::bad_request(
            "a mute must last between one minute and one year",
        ));
    }
    let minutes = i32::try_from(form.minutes)
        .map_err(|_| ChatError::bad_request("that mute duration is too long"))?;
    let saved = store::mute_notifications(&client, user.id(), minutes).await?;
    Ok(Json(saved).into_response())
}

pub async fn delete_mute(
    State(_state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<User>,
    DbConn(client): DbConn,
) -> Result<Response, ChatError> {
    require_chat(&user)?;
    let saved = store::unmute_notifications(&client, user.id()).await?;
    Ok(Json(saved).into_response())
}

fn check_body(settings: &ChatSettings, body: &str) -> Result<(), ChatError> {
    if body.chars().count() > settings.max_message_chars {
        return Err(ChatError::bad_request(format!(
            "a message may be at most {} characters",
            settings.max_message_chars
        )));
    }
    Ok(())
}

fn check_recipients(settings: &ChatSettings, recipients: &[String]) -> Result<(), ChatError> {
    if recipients.is_empty() {
        return Err(ChatError::bad_request("a message needs a recipient"));
    }
    if recipients.len() > settings.max_recipients {
        return Err(ChatError::bad_request(format!(
            "a message may be sent to at most {} people",
            settings.max_recipients
        )));
    }
    if recipients.iter().any(|name| name.trim().is_empty()) {
        return Err(ChatError::bad_request("a recipient name is empty"));
    }
    Ok(())
}

fn check_emoji(emoji: &str) -> Result<(), ChatError> {
    let length = emoji.chars().count();
    if length == 0 || length > 32 || emoji.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
        return Err(ChatError::bad_request("that is not a usable reaction"));
    }
    Ok(())
}

pub fn broadcast_message(state: &AppState, message: &ChatMessage, participants: &[String]) {
    for participant in participants {
        let event = json!({
            "type": "message",
            "message": message.for_viewer(participant),
        });
        state.hub.send(participant, &event);
    }
}

fn notify_recipients(state: &AppState, message: &ChatMessage, participants: &[String]) {
    for participant in participants {
        if participant == &message.sender.name {
            continue;
        }
        let event = json!({
            "type": "notification",
            "message": message.for_viewer(participant),
        });
        state.hub.send(participant, &event);
    }
}

fn send_emails(state: &AppState, targets: &[EmailTarget]) {
    if !state.settings.email.enabled {
        return;
    }
    // A recipient with a live chat socket already got the message through the web interface;
    // email is only for somebody who is not connected. "Live" means the client has answered
    // recently, so a socket a proxy kept open after the browser went away does not suppress mail.
    let mut targets_due = Vec::new();
    for target in targets {
        if target.frequency != "instant" {
            continue;
        }
        if state.hub.is_online(&target.username) {
            tracing::debug!("Not emailing {}: the chat socket is live", target.username);
            continue;
        }
        targets_due.push(target.clone());
    }
    if targets_due.is_empty() {
        return;
    }

    // Privacy: mail is handled by a relay and stored in a mailbox outside this service, so the
    // email says only that something arrived. The sender and the body stay in the chat.
    let subject = "New chat message";
    let body = "You have a new chat message. Sign in to Organizator chat to read it.";
    let settings = state.settings.email.clone();
    tokio::spawn(async move {
        for target in targets_due {
            match email::send(&settings, &target.email, subject, body).await {
                Ok(()) => tracing::info!("Emailed {} a new-message notice", target.username),
                Err(error) => tracing::warn!("Could not email {}: {error}", target.username),
            }
        }
    });
}

fn send_push_notifications(state: &AppState, message: &ChatMessage, targets: &[PushTarget]) {
    let Some(keys) = state.push_keys.clone() else {
        return;
    };
    // A page that says it is visible is already showing the message; a push would only repeat
    // it on the phone's lock screen. A hidden or closed page gets the notification.
    let targets: Vec<PushTarget> = targets
        .iter()
        .filter(|target| !state.hub.is_visible(&target.username))
        .cloned()
        .collect();
    if targets.is_empty() {
        return;
    }

    let body = if message.body.trim().is_empty() {
        "Sent you an attachment.".to_string()
    } else {
        message
            .body
            .replace(|character: char| character.is_whitespace(), " ")
            .chars()
            .take(140)
            .collect()
    };
    let payload = json!({
        "title": message.sender.name,
        "body": body,
        "tag": format!("chat-{}", message.id),
        "url": "/chat/",
    })
    .to_string();
    let pool = state.pool.clone();
    tokio::spawn(async move {
        let client = reqwest::Client::new();
        for target in targets {
            match push::send(&client, &keys, &target, &payload).await {
                Ok(()) => tracing::info!("Pushed a new-message notice to {}", target.username),
                Err(push::PushError::Expired) => {
                    match pool.get().await {
                        Ok(connection) => {
                            if let Err(error) =
                                store::forget_push_subscription(&connection, &target.endpoint)
                                    .await
                            {
                                tracing::warn!(
                                    "Could not forget an expired push subscription: {error:?}"
                                );
                            }
                        }
                        Err(error) => {
                            tracing::warn!("Could not remove an expired subscription: {error}")
                        }
                    }
                }
                Err(push::PushError::Other(error)) => {
                    tracing::warn!("Could not push to {}: {error}", target.username);
                }
            }
        }
    });
}

fn storage_name(id: Uuid, extension: &str) -> String {
    if extension.is_empty() {
        id.to_string()
    } else {
        format!("{id}.{extension}")
    }
}

/// The original name without a path, without control characters, and short enough for every
/// filesystem this is likely to meet.
fn safe_filename(original: &str) -> String {
    let name = Path::new(original)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("file");
    let cleaned: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(200)
        .collect();
    if cleaned.trim().is_empty() {
        "file".to_string()
    } else {
        cleaned
    }
}

fn extension_of(filename: &str) -> String {
    Path::new(filename)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            extension
                .chars()
                .filter(|character| character.is_ascii_alphanumeric())
                .take(16)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .unwrap_or_default()
}

fn guessed_mime(extension: &str) -> String {
    match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
    .to_string()
}

fn inline_safe(mime_type: &str) -> bool {
    matches!(
        mime_type,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    )
}

fn content_disposition(disposition: &str, filename: &str) -> String {
    let safe: String = filename
        .chars()
        .map(|character| {
            if character.is_ascii_graphic() && character != '"' && character != '\\' {
                character
            } else {
                '_'
            }
        })
        .collect();
    format!("{disposition}; filename=\"{safe}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_cannot_escape_the_attachment_directory() {
        assert_eq!(safe_filename("../../etc/passwd"), "passwd");
        assert_eq!(safe_filename("/tmp/photo.png"), "photo.png");
    }

    #[test]
    fn the_extension_is_kept_but_sanitised() {
        assert_eq!(extension_of("photo.PNG"), "png");
        assert_eq!(extension_of("archive.tar.gz"), "gz");
        assert_eq!(extension_of("no-extension"), "");
        assert_eq!(extension_of("weird.p!n@g"), "png");
    }

    #[test]
    fn the_storage_name_is_the_uuid_plus_the_extension() {
        let id = Uuid::parse_str("018f5f0e-1111-7abc-8def-0123456789ab").unwrap();
        assert_eq!(
            storage_name(id, "png"),
            "018f5f0e-1111-7abc-8def-0123456789ab.png"
        );
        assert_eq!(storage_name(id, ""), id.to_string());
    }

    #[test]
    fn the_history_query_reads_the_browser_spelling() {
        // The page sends beforeId; axum reads the query with this struct, so a snake_case field
        // here would silently never page back and the newest page would arrive again.
        let query: HistoryQuery =
            serde_urlencoded::from_str("beforeId=42&q=hello&sender=alice").unwrap();
        assert_eq!(query.before_id, Some(42));
        assert_eq!(query.q.as_deref(), Some("hello"));
        assert_eq!(query.sender.as_deref(), Some("alice"));
    }

    #[test]
    fn only_raster_images_are_rendered_inline() {
        assert!(inline_safe("image/png"));
        assert!(inline_safe("image/jpeg"));
        assert!(!inline_safe("image/svg+xml"));
        assert!(!inline_safe("text/html"));
        assert!(!inline_safe("application/pdf"));
    }

    #[test]
    fn a_filename_cannot_break_the_disposition_header() {
        assert_eq!(
            content_disposition("attachment", "a\"b\r\nc.pdf"),
            "attachment; filename=\"a_b__c.pdf\""
        );
    }

    #[test]
    fn a_message_longer_than_the_limit_is_refused() {
        let settings = ChatSettings {
            max_message_chars: 3,
            ..ChatSettings::default()
        };
        assert!(check_body(&settings, "abc").is_ok());
        assert!(check_body(&settings, "abcd").is_err());
        assert!(check_body(&settings, "😀😀😀").is_ok());
        assert!(check_body(&settings, "😀😀😀😀").is_err());
    }

    #[test]
    fn a_message_needs_a_recipient_and_no_more_than_the_limit() {
        let settings = ChatSettings {
            max_recipients: 2,
            ..ChatSettings::default()
        };
        assert!(check_recipients(&settings, &["alice".to_string()]).is_ok());
        assert!(check_recipients(&settings, &[]).is_err());
        assert!(check_recipients(&settings, &["a".into(), "b".into(), "c".into()]).is_err());
    }

    #[tokio::test]
    async fn an_online_recipient_is_not_emailed_and_an_offline_one_is() {
        use crate::hub::Hub;
        use crate::settings::{EmailSettings, PushSettings, Settings};
        use lib_axum_organizator::security::jot::Jot;
        use lib_axum_organizator::security::security_settings::SecurityConfig;
        use lib_axum_organizator::settings::{FileStorage, PostgresConfig};
        use std::sync::Arc;
        use std::time::Duration;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;

        // A minimal SMTP relay: enough of the dialogue for email::send, recording what arrives.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (deliveries_tx, mut deliveries) =
            tokio::sync::mpsc::unbounded_channel::<(String, String)>();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let deliveries_tx = deliveries_tx.clone();
                tokio::spawn(async move {
                    let (read_half, mut write_half) = socket.into_split();
                    let mut reader = BufReader::new(read_half);
                    let mut line = String::new();
                    write_half.write_all(b"220 test\r\n").await.unwrap();
                    let mut recipient = String::new();
                    loop {
                        line.clear();
                        if reader.read_line(&mut line).await.unwrap() == 0 {
                            break;
                        }
                        let command = line.trim_end();
                        if command.starts_with("EHLO") || command.starts_with("MAIL") {
                            write_half.write_all(b"250 ok\r\n").await.unwrap();
                        } else if command.starts_with("RCPT TO:") {
                            recipient = command.to_string();
                            write_half.write_all(b"250 ok\r\n").await.unwrap();
                        } else if command == "DATA" {
                            write_half.write_all(b"354 go\r\n").await.unwrap();
                            let mut body = String::new();
                            loop {
                                line.clear();
                                if reader.read_line(&mut line).await.unwrap() == 0 {
                                    break;
                                }
                                if line == ".\r\n" {
                                    break;
                                }
                                body.push_str(&line);
                            }
                            let _ = deliveries_tx.send((recipient.clone(), body));
                            write_half.write_all(b"250 queued\r\n").await.unwrap();
                        } else if command == "QUIT" {
                            write_half.write_all(b"221 bye\r\n").await.unwrap();
                            break;
                        } else {
                            write_half.write_all(b"250 ok\r\n").await.unwrap();
                        }
                    }
                });
            }
        });

        let settings = Settings {
            api_ip: "127.0.0.1:0".to_string(),
            postgres: PostgresConfig {
                user: "test".to_string(),
                password: "test".to_string(),
                host: "127.0.0.1".to_string(),
                port: 1,
                dbname: "test".to_string(),
                application_name: "chat-server-test".to_string(),
            },
            security: SecurityConfig::default(),
            file_storage: FileStorage {
                path: "/tmp".to_string(),
            },
            allowed_origins: Vec::new(),
            chat: ChatSettings::default(),
            email: EmailSettings {
                enabled: true,
                smtp_host: "127.0.0.1".to_string(),
                smtp_port: port,
                from_address: "chat@example.test".to_string(),
            },
            push: PushSettings::default(),
        };
        let pool = deadpool_postgres::Config {
            host: Some("127.0.0.1".to_string()),
            port: Some(1),
            user: Some("test".to_string()),
            password: Some("test".to_string()),
            dbname: Some("test".to_string()),
            ..Default::default()
        }
        .create_pool(
            Some(deadpool_postgres::Runtime::Tokio1),
            tokio_postgres::NoTls,
        )
        .unwrap();
        let jot = Jot::new(&settings.security).await.unwrap();

        let hub = Hub::default();
        let (online_tx, _online_rx) = tokio::sync::mpsc::unbounded_channel();
        hub.add("online", online_tx);

        let state = Arc::new(AppState {
            settings,
            pool,
            jot,
            hub,
            push_keys: None,
        });
        let targets = vec![
            EmailTarget {
                username: "online".to_string(),
                email: "online@example.test".to_string(),
                frequency: "instant".to_string(),
            },
            EmailTarget {
                username: "offline".to_string(),
                email: "offline@example.test".to_string(),
                frequency: "instant".to_string(),
            },
        ];
        send_emails(&state, &targets);

        let (recipient, body) = tokio::time::timeout(Duration::from_secs(5), deliveries.recv())
            .await
            .expect("no email was delivered")
            .expect("the delivery channel closed");
        assert_eq!(recipient, "RCPT TO:<offline@example.test>");
        assert!(body.contains("Subject: New chat message\r\n"));
        assert!(body.contains("You have a new chat message."));
        assert!(
            tokio::time::timeout(Duration::from_millis(200), deliveries.recv())
                .await
                .is_err(),
            "the online recipient must not receive an email"
        );
    }
}
