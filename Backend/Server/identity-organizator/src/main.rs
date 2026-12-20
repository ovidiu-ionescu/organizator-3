use argon2::PasswordHasher;
use argon2::password_hash::SaltString;
use argon2::password_hash::rand_core::OsRng;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::get;
use axum::{Extension, Form, Json};

use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordVerifier},
};
use axum::Router;
use axum::response::{IntoResponse, Response};
use axum_prometheus::PrometheusMetricLayer;
use lib_axum_organizator::app_error::AppError;
use lib_axum_organizator::axum_response_utils::build_axum_json_response;
use lib_axum_organizator::declare_api_doc;
use lib_axum_organizator::postgres::{self, DbConn};
use lib_axum_organizator::security::authorization_middleware::{
    RequireAdmin, authorization_middleware,
};
use lib_axum_organizator::security::check_security::{create_security_cookie, extract_jwt};
use lib_axum_organizator::security::jot::{Jot, PublicKey, User};
use lib_axum_organizator::settings::{EmailSettings, Settings};
use lib_axum_organizator::email;
use lib_axum_organizator::state::AppState;
use lib_axum_organizator::typedef::{HandlerResponse, SQLstr};
use mimalloc::MiMalloc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio_postgres::error::SqlState;
use tracing_subscriber::EnvFilter;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_swagger_ui::SwaggerUi;

use tracing::{debug, error, info, warn};

use crate::db::{Login, Role, fetch_login};
use crate::login_throttle::LoginThrottle;

mod account;
mod db;
mod login_throttle;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

#[tokio::main]
async fn main() {
    //Setup tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let settings = Settings::new();

    let state = Arc::new(AppState {
        pool: postgres::make_database_pool(settings.postgres.clone()).await,
        jot: Jot::new(&settings.security).await.unwrap(),
        settings: settings.clone(),
    });

    declare_api_doc!();
    info!(
        "Start the metrics listener on {}",
        state.settings.metrics_ip()
    );
    let (prometheus_layer, metrics_handler) = PrometheusMetricLayer::pair();
    let metrics_router = Router::new().route(
        "/metrics",
        get(move || async move { metrics_handler.render() }),
    );
    let metrics_listener = tokio::net::TcpListener::bind(&state.settings.metrics_ip())
        .await
        .unwrap();
    info!(
        "Listening on {} for metrics",
        metrics_listener.local_addr().unwrap()
    );

    let (public_router, mut open_api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(public_key_handler))
        .routes(routes!(login_handler))
        .routes(routes!(forgot_password_handler))
        .routes(routes!(reset_password_handler))
        .routes(routes!(verify_email_handler))
        .with_state(state.clone())
        .split_for_parts();

    let (protected_router, protected_api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(refresh_token_handler))
        .routes(routes!(logout_handler))
        .routes(routes!(me_handler))
        .routes(routes!(update_password_handler))
        .routes(routes!(get_user_roles, put_user_roles, create_user_handler))
        .routes(routes!(get_all_roles))
        .with_state(state.clone())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            authorization_middleware,
        ))
        .split_for_parts();

    // merge the specs
    open_api.merge(protected_api);
    let app = Router::new()
        .merge(public_router)
        .merge(protected_router)
        .fallback(not_found)
        .layer(prometheus_layer)
        .merge(SwaggerUi::new(settings.swagger_path).url("/api-docs/openapi.json", open_api));

    info!("Start the API listener on {}", state.settings.api_ip());
    let listener = tokio::net::TcpListener::bind(&state.settings.api_ip())
        .await
        .unwrap();
    info!("Listening on {} for API", listener.local_addr().unwrap());

    tokio::try_join!(
        axum::serve(metrics_listener, metrics_router),
        axum::serve(listener, app)
    )
    .unwrap();
}

async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

/// This endpoint returns the public key used to verify JWT tokens. It is a public endpoint and does
/// not require authentication.
#[utoipa::path(
    get,
    path = "/public",
    responses(
        (status = 200, description = "Public key retrieved successfully", body = PublicKey),
        (status = 500, description = "Failed to retrieve public key")
    ),
    tag = "PublicKey"
)]
async fn public_key_handler(State(state): State<Arc<AppState>>) -> Json<PublicKey> {
    info!("Received request for public key");
    Json(state.jot.get_public_key())
}

/// Refresh the JWT token. This endpoint requires a valid JWT token in the Authorization header.
/// The new token will be returned in the response body and also set as a cookie in the response
/// headers.
#[utoipa::path(
    get,
    path = "/refresh",
    params(
        ("x-organizator-client-version" = Option<String>, Header, description = "Optional header to indicate the client. 
         If present, the server will not return the JWT token in the response body.")
    ),
    responses(
        (status = 200, description = "Public key retrieved successfully", body = String),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Failed to retrieve public key")
    ),
    security(("bearer_auth" = [])),
    tag = "RefreshToken"
)]
async fn refresh_token_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    info!("Received request to refresh token");
    let Some(token) = extract_jwt(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            "No Authorization header".to_string(),
        );
    };
    let jot = &state.jot;

    match jot.refresh_token(token) {
        Ok(new_token) => {
            info!("Token refreshed successfully");
            (StatusCode::OK, new_token.clone())
        }
        Err(e) => {
            error!("Failed to refresh token: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to refresh token".to_string(),
            )
        }
    }
}

#[derive(Deserialize, ToSchema)]
struct LoginForm {
    /// Enter your username. It will be used to look up the user in the database.
    #[schema(example = "")]
    username: String,
    /// Enter your password. It will be hashed and compared to the stored hash in the database.
    #[schema(format = "password", example = "")]
    password: String,
    /// The login page's long-term checkbox: keep this browser signed in for 30 days instead of
    /// for the browser session. Submitted as the checkbox's own value, "on".
    #[serde(default)]
    #[schema(example = "on")]
    long_term: Option<String>,
}

/// Wrong passwords are counted for this process, which is the scope that matters while a single
/// binary serves the login route. See login_throttle.rs for what it does and what it does not.
static LOGIN_THROTTLE: LazyLock<LoginThrottle> = LazyLock::new(LoginThrottle::new);

#[utoipa::path(
    post,
    path = "/login",
    params(
        ("x-organizator-client-version" = Option<String>, Header, description = "Optional header to indicate the client. 
         If present, the server will not return the JWT token in the response body.")
    ),
    request_body(
        content = LoginForm,
        content_type = "application/x-www-form-urlencoded",
        description = "User login credentials submitted via form"
    ),
    responses(
        (status = 200, description = "Login successful"),
        (status = 401, description = "Invalid credentials"),
        (status = 400, description = "Malformed form submission"),
        (status = 429, description = "Too many wrong passwords for this username; the Retry-After header says how long to wait")
    ),
    tag = "Authentication"
)]
async fn login_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    // last extractor consumes the body
    Form(form): Form<LoginForm>,
) -> Result<Response, AppError> {
    info!("Received login request for username: {}", form.username);

    if form.username.is_empty() {
        error!("Username is empty");
        return Ok((StatusCode::BAD_REQUEST, "Username is empty").into_response());
    }

    // Checked before the password is verified and before a database connection is taken, so a
    // caller who is being made to wait learns nothing from the attempt and cannot use it to burn
    // the pool. Note this also means a failure during a wait does not extend the wait.
    let wait_left = LOGIN_THROTTLE.wait_left(&form.username);
    if wait_left > Duration::ZERO {
        warn!(
            "Login for 「{}」 refused, {}s left to wait",
            form.username,
            wait_left.as_secs()
        );
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, wait_left.as_secs().to_string())],
            "Too many failed attempts, try again later",
        )
            .into_response());
    }

    let client = state.pool.get().await.expect("Failed to get DB client");
    let login = fetch_login(&client, &form.username).await?;
    if !verify_password(&form.password, &login) {
        let wait = LOGIN_THROTTLE.record_failure(&form.username);
        warn!(
            "Bad password for 「{}」{}",
            form.username,
            match wait {
                Duration::ZERO => String::new(),
                wait => format!(", next attempt in {}s", wait.as_secs()),
            }
        );
        return Ok((StatusCode::UNAUTHORIZED, "Bad password").into_response());
    }
    LOGIN_THROTTLE.record_success(&form.username);

    let roles = db::get_roles_for_user(&client, &form.username).await?;
    // the token carries the names only; the descriptions are for the API to hand out, not the JWT
    let temp: Vec<&str> = roles.iter().map(|role| role.name.as_str()).collect();
    // The checkbox is the only thing that decides the lifetime: no user agent gets a longer
    // session on its own say-so.
    let long_term = form
        .long_term
        .as_deref()
        .is_some_and(|value| matches!(value, "on" | "true" | "1"));
    let new_token: String = state
        .jot
        .generate_token_for(&form.username, &temp, long_term)?;
    info!(
        "User 「{}」 logged in{}",
        &form.username,
        if long_term { " for the long term" } else { "" }
    );
    let cookie = create_security_cookie(&new_token, state.jot.cookie_age(long_term));
    debug!("cookie: 「{cookie}」");

    // if it has the web client header, return just the cookie
    Ok(if headers.get("x-organizator-client-version").is_some() {
        (
            StatusCode::NO_CONTENT,
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                (header::SET_COOKIE, &cookie),
                (header::SERVER, "hyper"),
            ],
            "",
        )
            .into_response()
    } else {
        (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                (header::SET_COOKIE, &cookie),
                (header::SERVER, "hyper"),
            ],
            new_token,
        )
            .into_response()
    })
}

pub fn verify_password(password: &str, login: &Login) -> bool {
    if let Some(password_hash_string) = &login.password_hash {
        // parse the password hash string into a PasswordHash struct
        let password_hash = match PasswordHash::new(password_hash_string) {
            Ok(hash) => hash,
            Err(e) => {
                error!(
                    "Failed to parse password hash for user 「{:?}」: {:?}",
                    login.username, e
                );
                return false;
            }
        };
        let ok = Argon2::default()
            .verify_password(password.as_bytes(), &password_hash)
            .is_ok();
        if ok {
            info!("Password for user 「{:?}」is correct", login.username);
        } else {
            warn!(
                "Password hash found for user 「{:?}」 but password is incorrect",
                login.username
            );
        }
        ok
    } else {
        warn!("No password hash found for user 「{:?}」", login.username);
        false
    }
}

/// there is no real logout but for a browser client, we can clear the cookie by setting it to empty
/// and max-age=0
#[utoipa::path(
    get,
    path = "/logout",
    security(("bearer_auth" = [])),
    tag = "Logout"
)]
async fn logout_handler() -> impl IntoResponse {
    info!("Received request to logout");
    let cookie = "__Host-jwt=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0;".to_string();
    (
        StatusCode::NO_CONTENT,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::SET_COOKIE, &cookie),
            (header::SERVER, "axum"),
        ],
        "",
    )
        .into_response()
}

/// The shortest new password accepted. Length is what actually resists guessing: character-class
/// rules rarely add entropy, because they push everyone towards the same shapes (Password1!) and
/// towards reuse. Ten is the floor asked for here; longer would be better.
const MIN_PASSWORD_LENGTH: usize = 10;
/// A ceiling so a huge body cannot make one Argon2 call expensive for little reason; no
/// ordinary password comes close.
const MAX_PASSWORD_LENGTH: usize = 1024;

/// Common passwords that are at least MIN_PASSWORD_LENGTH long, lower case, one per line, compiled
/// into the binary like the SQL is. See the header of that file for its source and what was
/// dropped. Shorter entries are left out on purpose: the length rule already rejects those, so
/// keeping them would only grow the binary.
static COMMON_PASSWORDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    include_str!("data/common-passwords.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
});

/// Why this new password is too easy to guess, or None when it is acceptable.
///
/// The comparisons are case-insensitive on purpose: Password123 is no less common than password123,
/// and `admin2026` is no better than `Admin2026`. Nothing is trimmed — a leading or trailing space
/// is a legitimate part of a password, and silently ignoring it would store something other than
/// what was typed.
fn password_problem(password: &str, username: &str) -> Option<String> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return Some(format!(
            "New password must be at least {MIN_PASSWORD_LENGTH} characters"
        ));
    }
    if password.chars().count() > MAX_PASSWORD_LENGTH {
        return Some(format!(
            "New password must be at most {MAX_PASSWORD_LENGTH} characters"
        ));
    }

    let lowered = password.to_lowercase();
    if COMMON_PASSWORDS.contains(lowered.as_str()) {
        return Some("That password is one of the most commonly used ones".to_string());
    }
    if !username.is_empty() && lowered.contains(&username.to_lowercase()) {
        return Some("New password must not contain the username".to_string());
    }

    None
}

#[derive(Deserialize, Debug, Clone, ToSchema)]
struct ChangePasswordForm {
    /// Only required if admin is changing another user's account.
    #[schema(example = "")]
    username: Option<String>,
    /// Your old password. Always required, even for an admin changing someone else.
    #[schema(format = "password", example = "")]
    old_password: String,
    /// New user password. Omitted for an email-only change.
    #[serde(default)]
    #[schema(format = "password", example = "")]
    new_password: Option<String>,
    /// Optional recovery email address to set (or re-send verification for). Omitted when only
    /// the password is being changed.
    #[serde(default)]
    email: Option<String>,
}

/// Change your own password or email, or — as an admin — another user's.
///
/// One endpoint for both fields because both require the same proof (the requester's current
/// password) and the same permission check. Either field may be given alone; at least one is
/// required. Setting a new email address marks it unverified and sends a verification link;
/// changing the password invalidates outstanding password-reset links.
#[utoipa::path(
    post,
    path = "/password",
    request_body(
        content = ChangePasswordForm,
        content_type = "application/x-www-form-urlencoded",
        description = "Form submission for changing a password and/or recovery email. The requester must provide their old password. If the requester is an admin, they can change another user's account by providing the username."
    ),
    responses(
        (status = 200, description = "The change was applied"),
        (status = 400, description = "Bad old password"),
        (status = 403, description = "Forbidden: You are not allowed to change this user's account"),
        (status = 409, description = "That email address is already in use"),
        (status = 422, description = "The new password or email address was refused"),
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "ChangePassword",
)]
#[axum::debug_handler]
async fn update_password_handler(
    State(state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(mut client): DbConn,
    Form(form): Form<ChangePasswordForm>,
) -> Result<Response, AppError> {
    let requester_name = requester.id().to_string();

    // check the old password was correctly supplied
    // old password is the requester's password
    let login = fetch_login(&client, &requester_name).await?;
    if !verify_password(&form.old_password, &login) {
        return Ok(plain_text(StatusCode::BAD_REQUEST, "Bad old password"));
    }

    // use the form username if supplied and not empty, otherwise use the requester
    let username = match form.username.as_deref() {
        Some(username) if !username.is_empty() => username.to_string(),
        _ => requester_name.clone(),
    };
    // let's check if the requester is allowed to change the account for the username.
    // The users table enforces this again per row with its update_policy, which admits only the
    // row matching organizator.current_user — or any row when the current user is an admin.
    if username != requester_name && !requester.is_admin() {
        return Ok(plain_text(
            StatusCode::FORBIDDEN,
            "You are not allowed to change this user's account",
        ));
    }

    let wants_password = form.new_password.is_some();
    let wants_email = form.email.is_some();
    if !wants_password && !wants_email {
        return Ok(plain_text(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Nothing to change",
        ));
    }

    // Refused only once the caller has proven who they are and that they may touch this user, so a
    // failure there is reported instead of a complaint about the new password.
    let password_hash = match form.new_password.as_deref() {
        Some(new_password) => {
            if let Some(problem) = password_problem(new_password, &username) {
                return Ok(plain_text(StatusCode::UNPROCESSABLE_ENTITY, problem));
            }
            let salt = SaltString::generate(&mut OsRng);
            let argon2 = Argon2::default();
            Some(
                argon2
                    .hash_password(new_password.as_bytes(), &salt)?
                    .to_string(),
            )
        }
        None => None,
    };

    let normalized_email = match form.email.as_deref() {
        Some(raw) => match account::normalize_email(raw) {
            Ok(email) => Some(email),
            Err(problem) => return Ok(plain_text(StatusCode::UNPROCESSABLE_ENTITY, problem)),
        },
        None => None,
    };

    let tx = client.transaction().await?;
    tx.query_one(
        include_str!("sql/set_requester.sql"),
        &[&requester_name],
    )
    .await?;

    let account_row = tx
        .query_opt(include_str!("sql/get_user_account.sql"), &[&username])
        .await?;
    let Some(account_row) = account_row else {
        tx.rollback().await?;
        return Ok(plain_text(StatusCode::NOT_FOUND, "No such user"));
    };
    let user_id: i32 = account_row.get("id");
    let current_email: Option<String> = account_row.get("email");
    let current_verified: bool = account_row.get("email_verified");

    if let Some(password_hash) = password_hash.as_deref() {
        let updated = tx
            .execute(
                include_str!("sql/update_password.sql"),
                &[&password_hash, &username],
            )
            .await?;
        if updated != 1 {
            return Err(AppError::from(format!(
                "password update affected {updated} rows for user {user_id}"
            )));
        }
        // Any reset link sent before this password change stops working now.
        tx.execute(
            include_str!("sql/invalidate_reset_tokens.sql"),
            &[&username],
        )
        .await?;
    }

    let mut verification_to_send: Option<(String, String)> = None;
    let mut email_unchanged = false;
    if let Some(email) = normalized_email.as_deref() {
        let in_use: bool = tx
            .query_one(include_str!("sql/email_in_use.sql"), &[&email, &user_id])
            .await?
            .get("in_use");
        if in_use {
            tx.rollback().await?;
            return Ok(plain_text(
                StatusCode::CONFLICT,
                "That email address is already in use",
            ));
        }
        let same = current_email
            .as_deref()
            .is_some_and(|current| current.eq_ignore_ascii_case(email));
        if same && current_verified {
            email_unchanged = true;
        } else {
            match tx
                .execute(include_str!("sql/update_email.sql"), &[&email, &user_id])
                .await
            {
                Ok(updated) if updated == 1 => {}
                Ok(updated) => {
                    return Err(AppError::from(format!(
                        "email update affected {updated} rows for user {user_id}"
                    )));
                }
                Err(error) if error.code() == Some(&SqlState::UNIQUE_VIOLATION) => {
                    tx.rollback().await?;
                    return Ok(plain_text(
                        StatusCode::CONFLICT,
                        "That email address is already in use",
                    ));
                }
                Err(error) => return Err(error.into()),
            }
            // Changing the address invalidates every link sent for the old one. A new
            // verification link is then stored against the new address; the token exists in
            // cleartext only until it is put in the email after the commit.
            tx.execute(include_str!("sql/delete_user_tokens.sql"), &[&user_id])
                .await?;
            let token = account::generate_token();
            let hash = account::token_hash(&token);
            let purpose = "verify_email";
            let email_param: Option<&str> = Some(email);
            tx.execute(
                include_str!("sql/insert_account_token.sql"),
                &[
                    &hash,
                    &user_id,
                    &purpose,
                    &email_param,
                    &account::EMAIL_VERIFY_TTL_SECONDS,
                ],
            )
            .await?;
            verification_to_send = Some((email.to_string(), token));
        }
    }
    tx.commit().await?;

    if let Some((to, token)) = verification_to_send {
        spawn_verification_email(
            state.settings.email.clone(),
            state.settings.public_url.clone(),
            to.clone(),
            token,
        );
        let mut message = String::new();
        if password_hash.is_some() {
            message.push_str("Password updated. ");
        }
        message.push_str(&format!("Verification email sent to {to}"));
        info!("User 「{requester_name}」 updated password or email for 「{username}」");
        return Ok(plain_text(StatusCode::OK, message));
    }

    if password_hash.is_some() {
        info!("User 「{requester_name}」 updated password for 「{username}」");
        let message = if email_unchanged {
            "Password updated. Email unchanged."
        } else {
            "Password updated"
        };
        Ok(plain_text(StatusCode::OK, message))
    } else {
        info!("User 「{requester_name}」 left email unchanged for 「{username}」");
        Ok(plain_text(StatusCode::OK, "Email unchanged"))
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct MeResponse {
    /// The name the caller signed in with, which is what /password takes as `username`.
    name: String,
    /// The same test /user-roles and /roles make before letting the caller through.
    is_admin: bool,
    /// What the caller may reach, which is the one part of the user list a non-admin still gets to
    /// see: their own roles, so they can tell which systems they have access to.
    roles: Vec<Role>,
    /// The recovery address on the account, if one is set.
    email: Option<String>,
    /// Whether that address has been verified by a link sent to it. Only a verified address is
    /// used to send password reset links.
    email_verified: bool,
}

/// Who the caller is, so a client can tell what to show them: the whole user list for an admin,
/// and only the caller's own roles and password form for anybody else.
#[utoipa::path(
    get,
    path = "/me",
    responses(
        (status = 200, description = "The caller's name, whether they are an admin, and their roles", body = MeResponse),
        (status = 401, description = "Invalid credentials"),
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Me",
)]
#[axum::debug_handler]
async fn me_handler(
    State(state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
) -> Result<Json<MeResponse>, AppError> {
    let client = state.pool.get().await.expect("Failed to get DB client");
    let roles = db::get_roles_for_user(&client, &requester.id()).await?;
    let is_admin = requester.is_admin();
    let account = db::fetch_user_account(&client, requester.id()).await?;
    Ok(Json(MeResponse {
        name: requester.into_id(),
        is_admin,
        roles,
        email: account.as_ref().and_then(|account| account.email.clone()),
        email_verified: account.as_ref().is_some_and(|account| account.email_verified),
    }))
}

/// Get all the users and their individual roles
#[utoipa::path(
    get,
    path = "/user-roles",
    responses(
        (
            status = 200, 
            description = "",
            body = Object,
            example = json!([
              {
                "id": 1,
                "name": "admin",
                "roles": [
                  {
                    "id": 1,
                    "name": "orgadm",
                    "description": "Organizator administrator"
                  },
                  {
                    "id": 2,
                    "name": "org",
                    "description": "Organizator user"
                  },
                  {
                    "id": 3,
                    "name": "photo",
                    "description": "Access to photos"
                  }
                ]
              },
              {
                "id": 2,
                "name": "user",
                "roles": [
                  {
                    "id": 2,
                    "name": "org",
                    "description": "Organizator user"
                  },
                  {
                    "id": 3,
                    "name": "photo",
                    "description": "Access to photos"
                  }
                ]
              },
              {
                "id": 3,
                "name": "guest",
                "roles": [
                  {
                    "id": 2,
                    "name": "org",
                    "description": "Organizator user"
                  },
                  {
                    "id": 3,
                    "name": "photo",
                    "description": "Access to photos"
                  }
                ]
              }
            ]
            )
        ),
        (status = 401, description = "Invalid credentials"),
        (status = 403, description = "You need to be an admin to access this endpoint"),
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "UserRoles",
)]
#[axum::debug_handler]
async fn get_user_roles(
    State(state): State<Arc<AppState>>,
    _admin: RequireAdmin,
) -> HandlerResponse {
    let client = state.pool.get().await.expect("Failed to get DB client");
    let json = db::get_json_query(
        &client,
        SQLstr(include_str!("sql/get_users_and_roles.sql")),
        &[],
    )
    .await?;
    build_axum_json_response(json)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct UserRoleUpdate {
    user_id: i64,
    role_ids: Vec<i64>,
}

#[utoipa::path(
    put,
    path = "/user-roles",
    security(
        ("bearer_auth" = [])
    ),
    request_body = Vec<UserRoleUpdate>,
    responses(
        (status = 204, description = "Roles updated successfully"),
        (status = 500, description = "Database error")
    ),
    tag = "UserRoles",
)]
#[axum::debug_handler]
async fn put_user_roles(
    State(state): State<Arc<AppState>>,
    _admin: RequireAdmin,
    Json(payload): Json<Vec<UserRoleUpdate>>,
) -> HandlerResponse {
    // Collect distinct user IDs being targeted
    let target_user_ids: Vec<i64> = payload.iter().map(|u| u.user_id).collect();

    // Flatten user_id and role_id pairs into parallel vectors for UNNEST
    let mut flat_user_ids: Vec<i64> = Vec::new();
    let mut flat_role_ids: Vec<i64> = Vec::new();

    for update in &payload {
        for &role_id in &update.role_ids {
            flat_user_ids.push(update.user_id);
            flat_role_ids.push(role_id);
        }
    }
    let client = state.pool.get().await.expect("Failed to get DB client");
    client
        .execute(
            include_str!("sql/put_users_and_roles.sql"),
            &[&target_user_ids, &flat_user_ids, &flat_role_ids],
        )
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct CreateUserForm {
    /// The username the new user will sign in with. It has to be free; names are unique.
    username: String,
    /// The initial password, hashed before it reaches the database.
    #[schema(format = "password")]
    password: String,
    /// Roles to assign. An empty list creates a user who can sign in but has no access yet.
    #[serde(default)]
    role_ids: Vec<i64>,
    /// Optional recovery email address. A verification link is sent to it; until it is verified
    /// the address cannot be used for a password reset.
    #[serde(default)]
    email: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct CreatedUser {
    id: i64,
    name: String,
}

/// Create a user. Admin only.
///
/// `POST /user-roles` rather than a new `/users` path: nginx forwards only the identity paths in
/// its `user-roles|roles|password|me|logout` rule to this service, and a new path would fall
/// through to the memo server. The body is JSON; the password policy is the same one /password
/// enforces, and the users insert policy makes the database check the admin bit again.
#[utoipa::path(
    post,
    path = "/user-roles",
    request_body = CreateUserForm,
    responses(
        (status = 201, description = "The user was created", body = CreatedUser),
        (status = 400, description = "The username or a role is invalid"),
        (status = 409, description = "A user with that username already exists"),
        (status = 422, description = "The password was refused"),
        (status = 401, description = "Invalid credentials"),
        (status = 403, description = "You need to be an admin to create users"),
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "UserRoles",
)]
#[axum::debug_handler]
async fn create_user_handler(
    State(state): State<Arc<AppState>>,
    _admin: RequireAdmin,
    Extension(requester): Extension<User>,
    DbConn(mut client): DbConn,
    Json(form): Json<CreateUserForm>,
) -> Result<Response, AppError> {
    if form.username.is_empty() {
        return Ok((StatusCode::BAD_REQUEST, "Username is required").into_response());
    }
    if form.username.trim() != form.username {
        return Ok((
            StatusCode::BAD_REQUEST,
            "Username must not start or end with a space",
        )
            .into_response());
    }
    if form.username.chars().count() > 255 {
        return Ok((StatusCode::BAD_REQUEST, "Username is too long").into_response());
    }
    if let Some(problem) = password_problem(&form.password, &form.username) {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, problem).into_response());
    }
    let email = match form
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => match account::normalize_email(raw) {
            Ok(email) => Some(email),
            Err(problem) => return Ok(plain_text(StatusCode::UNPROCESSABLE_ENTITY, problem)),
        },
        None => None,
    };

    let mut role_ids = form.role_ids;
    role_ids.sort_unstable();
    role_ids.dedup();

    let salt = SaltString::generate(&mut OsRng);
    let password_hash = Argon2::default()
        .hash_password(form.password.as_bytes(), &salt)?
        .to_string();

    // The users insert policy checks organizator.current_user_is_admin; set_requester.sql runs
    // set_current_user() in this transaction, so the same database rule that admits the admin
    // also applies here rather than being assumed from the JWT alone.
    let tx = client.transaction().await?;
    tx.query_one(include_str!("sql/set_requester.sql"), &[&requester.id()])
        .await?;

    if !role_ids.is_empty() {
        let found = tx
            .query(include_str!("sql/get_roles_by_ids.sql"), &[&role_ids])
            .await?;
        if found.len() != role_ids.len() {
            tx.rollback().await?;
            return Ok((
                StatusCode::BAD_REQUEST,
                "One or more selected roles do not exist",
            )
                .into_response());
        }
    }

    if let Some(ref email) = email {
        let no_id: Option<i32> = None;
        let in_use: bool = tx
            .query_one(include_str!("sql/email_in_use.sql"), &[&email, &no_id])
            .await?
            .get("in_use");
        if in_use {
            tx.rollback().await?;
            return Ok(plain_text(
                StatusCode::CONFLICT,
                "That email address is already in use",
            ));
        }
    }

    let created = match tx
        .query_one(
            include_str!("sql/create_user.sql"),
            &[&form.username, &password_hash, &email],
        )
        .await
    {
        Ok(row) => row,
        Err(error) if error.code() == Some(&SqlState::UNIQUE_VIOLATION) => {
            tx.rollback().await?;
            let email_conflict = error
                .as_db_error()
                .and_then(|db_error| db_error.constraint())
                == Some("users_email_unique");
            return Ok(plain_text(
                StatusCode::CONFLICT,
                if email_conflict {
                    "That email address is already in use"
                } else {
                    "A user with that username already exists"
                },
            ));
        }
        Err(error) => return Err(error.into()),
    };
    // users.id is integer while user_roles.user_id is bigint; widen before binding the latter.
    let user_id = created.get::<_, i32>("id");
    let user_id_64 = i64::from(user_id);

    if !role_ids.is_empty() {
        tx.execute(
            include_str!("sql/assign_user_roles.sql"),
            &[&user_id_64, &role_ids],
        )
        .await?;
    }

    let mut verification_to_send: Option<(String, String)> = None;
    if let Some(ref email) = email {
        let token = account::generate_token();
        let hash = account::token_hash(&token);
        let purpose = "verify_email";
        let email_param: Option<&str> = Some(email);
        tx.execute(
            include_str!("sql/insert_account_token.sql"),
            &[
                &hash,
                &user_id,
                &purpose,
                &email_param,
                &account::EMAIL_VERIFY_TTL_SECONDS,
            ],
        )
        .await?;
        verification_to_send = Some((email.clone(), token));
    }
    tx.commit().await?;

    if let Some((to, token)) = verification_to_send {
        spawn_verification_email(
            state.settings.email.clone(),
            state.settings.public_url.clone(),
            to,
            token,
        );
    }
    info!(
        "Admin 「{}」 created user 「{}」 with roles {:?}",
        requester.id(),
        form.username,
        role_ids
    );
    Ok((
        StatusCode::CREATED,
        Json(CreatedUser {
            id: user_id_64,
            name: form.username,
        }),
    )
        .into_response())
}

/// Get all roles
#[utoipa::path(
    get,
    path = "/roles",
    responses(
        (
            status = 200, 
            description = "",
            body = Object,
            example = json!([
                {
                  "id": 1,
                  "name": "orgadm",
                  "description": "Organizator administrator",
                  "created_at": "2026-09-06T05:39:45.367601+00:00"
                },
                {
                  "id": 2,
                  "name": "org",
                  "description": "Organizator user",
                  "created_at": "2026-09-06T05:39:45.367601+00:00"
                },
                {
                  "id": 3,
                  "name": "photo",
                  "description": "Access to photos",
                  "created_at": "2026-09-06T05:39:45.367601+00:00"
                }
              ]
            )
        ),
        (status = 401, description = "Invalid credentials"),
        (status = 403, description = "You need to be an admin to access this endpoint"),
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "UserRoles",
)]
#[axum::debug_handler]
async fn get_all_roles(
    State(state): State<Arc<AppState>>,
    _admin: RequireAdmin,
) -> HandlerResponse {
    let client = state.pool.get().await.expect("Failed to get DB client");
    let json =
        db::get_json_query(&client, SQLstr(include_str!("sql/get_all_roles.sql")), &[]).await?;
    build_axum_json_response(json)
}


// ---------------------------------------------------------------------------
// Account recovery: forgot password, reset password, verify email
// ---------------------------------------------------------------------------

/// What a forgot-password request always answers, whether or not the name matched an account
/// and whether or not an email went out. The response is built before any lookup happens, so
/// timing says nothing either.
const FORGOT_RESPONSE: &str =
    "If an account matches that username or email, we have sent further instructions to the email address on file.";

const INVALID_RESET_LINK: &str = "This reset link is invalid or has expired.";
const INVALID_VERIFY_LINK: &str = "This verification link is invalid or has expired.";

/// Throttles for the public recovery endpoints, in the same shape as the login throttle: a few
/// attempts free, then an exponentially growing wait. They are keyed both by the identifier a
/// request names and by the source IP, so one address cannot spray many identifiers and one
/// identifier cannot be hammered from many addresses.
static FORGOT_IDENTIFIER_THROTTLE: LazyLock<LoginThrottle> = LazyLock::new(LoginThrottle::new);
static FORGOT_IP_THROTTLE: LazyLock<LoginThrottle> = LazyLock::new(LoginThrottle::new);
/// Wrong or expired reset/verification tokens are counted per source IP. Tokens have 256 bits
/// of entropy and cannot be guessed; this is defence in depth against a broken client loop or
/// someone trying, and keeps the database from answering an unbounded stream of guesses.
static RESET_IP_THROTTLE: LazyLock<LoginThrottle> = LazyLock::new(LoginThrottle::new);
static VERIFY_IP_THROTTLE: LazyLock<LoginThrottle> = LazyLock::new(LoginThrottle::new);

fn client_ip(headers: &HeaderMap) -> String {
    let raw = headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .or_else(|| {
            headers
                .get("x-forwarded-for")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(',').next())
        })
        .unwrap_or("unknown");
    let cleaned: String = raw
        .chars()
        .filter(|character| !character.is_control())
        .take(64)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed.to_string()
    }
}

fn too_many_requests(wait: Duration) -> Response {
    let seconds = wait.as_secs().max(1).to_string();
    (
        StatusCode::TOO_MANY_REQUESTS,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::RETRY_AFTER, seconds.as_str()),
        ],
        "Too many attempts, try again later",
    )
        .into_response()
}

fn plain_text(status: StatusCode, body: impl Into<String>) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body.into(),
    )
        .into_response()
}

fn reset_email_body(public_url: &str, token: &str) -> String {
    let link = format!(
        "{}/reset.html#reset={token}",
        public_url.trim_end_matches('/')
    );
    format!(
        "Someone asked to reset the password for your Organizator account.\n\n\
Open this link within {} minutes to choose a new password:\n\n{link}\n\n\
If you did not ask for this, you can ignore this message; your password has not been changed. \
The link works once and then stops working.\n",
        account::PASSWORD_RESET_TTL_SECONDS / 60
    )
}

fn verify_email_body(public_url: &str, token: &str) -> String {
    let link = format!(
        "{}/reset.html#verify={token}",
        public_url.trim_end_matches('/')
    );
    format!(
        "Please confirm this email address for your Organizator account by opening this link:\n\n\
{link}\n\n\
The link works once and expires in {} hours. If you did not ask for this, you can ignore this \
message.\n",
        account::EMAIL_VERIFY_TTL_SECONDS / 3600
    )
}

fn spawn_verification_email(
    settings: EmailSettings,
    public_url: String,
    to: String,
    token: String,
) {
    tokio::spawn(async move {
        let body = verify_email_body(&public_url, &token);
        if let Err(error) = email::send(
            &settings,
            &to,
            "Verify your email address for Organizator",
            &body,
        )
        .await
        {
            warn!("Could not send the email verification message: {error}");
        }
    });
}

/// The work behind a forgot-password request, off the response path so how long it takes says
/// nothing about whether an account existed or an email was sent.
async fn send_forgot_email(state: Arc<AppState>, identifier: String) -> Result<(), String> {
    if !state.settings.email.enabled {
        return Ok(());
    }
    let mut client = state
        .pool
        .get()
        .await
        .map_err(|error| format!("acquiring a database connection: {error}"))?;
    let Some(user) = db::find_user_for_reset(&client, &identifier)
        .await
        .map_err(|error| format!("looking up the account: {error}"))?
    else {
        return Ok(());
    };
    let Some(email) = user
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(());
    };

    // A verified address gets a reset link; an unverified one gets another verification
    // message. In either case only the digest of the token is stored, and only a fresh token
    // replaces the old one after the per-account cooldown.
    let (purpose, ttl_seconds, token_email) = if user.email_verified {
        ("password_reset", account::PASSWORD_RESET_TTL_SECONDS, None)
    } else {
        (
            "verify_email",
            account::EMAIL_VERIFY_TTL_SECONDS,
            Some(email),
        )
    };

    let token = account::generate_token();
    let hash = account::token_hash(&token);
    match db::issue_account_token(
        &mut client,
        user.id,
        purpose,
        token_email,
        &hash,
        ttl_seconds,
        account::TOKEN_COOLDOWN_SECONDS,
    )
    .await
    .map_err(|error| format!("storing the recovery token: {error}"))?
    {
        db::TokenIssued::Cooldown => return Ok(()),
        db::TokenIssued::Issued => {}
    }

    let public_url = state.settings.public_url.clone();
    if purpose == "password_reset" {
        let body = reset_email_body(&public_url, &token);
        email::send(
            &state.settings.email,
            email,
            "Reset your Organizator password",
            &body,
        )
        .await
        .map_err(|error| format!("sending the reset message: {error}"))?;
        info!("Password reset email sent for user id {}", user.id);
    } else {
        let body = verify_email_body(&public_url, &token);
        email::send(
            &state.settings.email,
            email,
            "Verify your email address for Organizator",
            &body,
        )
        .await
        .map_err(|error| format!("sending the verification message: {error}"))?;
        info!("Verification email sent for user id {}", user.id);
    }
    Ok(())
}

#[derive(Deserialize, ToSchema)]
struct ForgotPasswordForm {
    /// Username or the email address on the account.
    #[schema(example = "")]
    identifier: String,
}

/// Start a password reset by email.
///
/// Always answers with the same message; an unknown name, an account with no address and an
/// account whose email went out are indistinguishable. Chosen throttles count every request —
/// whether or not the account exists — so a 429 does not reveal which names are real either.
#[utoipa::path(
    post,
    path = "/login/forgot",
    request_body(
        content = ForgotPasswordForm,
        content_type = "application/x-www-form-urlencoded",
        description = "Username or email address to send password reset instructions to"
    ),
    responses(
        (status = 200, description = "The message is the same whether or not an account matched"),
        (status = 400, description = "No username or email was given"),
        (status = 429, description = "Too many requests; Retry-After says how long to wait")
    ),
    tag = "Authentication"
)]
async fn forgot_password_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Form(form): Form<ForgotPasswordForm>,
) -> Response {
    let ip_key = format!("forgot-ip:{}", client_ip(&headers));
    let identifier = form.identifier.trim();
    let identifier_key = format!("forgot-id:{}", identifier.to_lowercase());
    let wait = FORGOT_IP_THROTTLE
        .wait_left(&ip_key)
        .max(FORGOT_IDENTIFIER_THROTTLE.wait_left(&identifier_key));
    if wait > Duration::ZERO {
        return too_many_requests(wait);
    }
    FORGOT_IP_THROTTLE.record_failure(&ip_key);
    FORGOT_IDENTIFIER_THROTTLE.record_failure(&identifier_key);

    if identifier.is_empty() || identifier.chars().count() > 320 {
        return plain_text(
            StatusCode::BAD_REQUEST,
            "Enter your username or email address.",
        );
    }

    let identifier = identifier.to_string();
    tokio::spawn(async move {
        if let Err(error) = send_forgot_email(state, identifier).await {
            warn!("Password reset request could not be completed: {error}");
        }
    });

    plain_text(StatusCode::OK, FORGOT_RESPONSE)
}

#[derive(Deserialize, ToSchema)]
struct ResetPasswordForm {
    token: String,
    #[schema(format = "password", example = "")]
    new_password: String,
}

/// Complete a password reset with a token from the email.
///
/// The token is validated, consumed and the password changed in one transaction; a token that
/// is expired, already used, or unknown all get the same plain refusal. The new password goes
/// through the same policy as every other password change.
#[utoipa::path(
    post,
    path = "/login/reset",
    request_body(
        content = ResetPasswordForm,
        content_type = "application/x-www-form-urlencoded",
        description = "The reset token and the new password"
    ),
    responses(
        (status = 204, description = "The password was changed"),
        (status = 400, description = "The reset link is invalid or has expired"),
        (status = 422, description = "The new password was refused by the password policy"),
        (status = 429, description = "Too many attempts; Retry-After says how long to wait")
    ),
    tag = "Authentication"
)]
async fn reset_password_handler(
    State(_state): State<Arc<AppState>>,
    headers: HeaderMap,
    DbConn(mut client): DbConn,
    Form(form): Form<ResetPasswordForm>,
) -> Result<Response, AppError> {
    let ip_key = format!("reset-ip:{}", client_ip(&headers));
    let wait = RESET_IP_THROTTLE.wait_left(&ip_key);
    if wait > Duration::ZERO {
        return Ok(too_many_requests(wait));
    }

    let token = form.token.trim();
    if !account::token_is_well_formed(token) {
        RESET_IP_THROTTLE.record_failure(&ip_key);
        return Ok(plain_text(StatusCode::BAD_REQUEST, INVALID_RESET_LINK));
    }
    let hash = account::token_hash(token);

    let tx = client.transaction().await?;
    let row = tx
        .query_opt(
            include_str!("sql/lock_password_reset_token.sql"),
            &[&hash],
        )
        .await?;
    let Some(row) = row else {
        tx.rollback().await?;
        RESET_IP_THROTTLE.record_failure(&ip_key);
        return Ok(plain_text(StatusCode::BAD_REQUEST, INVALID_RESET_LINK));
    };
    let user_id: i32 = row.get("user_id");
    let username: Option<String> = row.get("username");
    let Some(username) = username else {
        tx.rollback().await?;
        RESET_IP_THROTTLE.record_failure(&ip_key);
        return Ok(plain_text(StatusCode::BAD_REQUEST, INVALID_RESET_LINK));
    };

    if let Some(problem) = password_problem(&form.new_password, &username) {
        tx.rollback().await?;
        return Ok(plain_text(StatusCode::UNPROCESSABLE_ENTITY, problem));
    }

    let salt = SaltString::generate(&mut OsRng);
    let password_hash = Argon2::default()
        .hash_password(form.new_password.as_bytes(), &salt)?
        .to_string();

    // The transaction's current user is the account the token belongs to. The users UPDATE
    // policy admits that row (or an admin); setting it from the server-side token lookup is
    // what lets an unauthenticated reset write the password without the service bypassing RLS.
    tx.query_one(include_str!("sql/set_requester.sql"), &[&username])
        .await?;
    let updated = tx
        .execute(
            include_str!("sql/update_password.sql"),
            &[&password_hash, &username],
        )
        .await?;
    if updated != 1 {
        return Err(AppError::from(format!(
            "password reset updated {updated} rows for user {user_id}"
        )));
    }
    // One use consumes every outstanding token for the account: the reset link itself, any
    // earlier reset links and any email verification links. A password change invalidates them.
    tx.execute(include_str!("sql/delete_user_tokens.sql"), &[&user_id])
        .await?;
    tx.commit().await?;

    RESET_IP_THROTTLE.record_success(&ip_key);
    info!("Password reset completed for user id {user_id}");
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize, ToSchema)]
struct VerifyEmailForm {
    token: String,
}

/// Verify an email address from a link sent to it. The token is bound to the address it was
/// issued for: if the address has changed since, the link is refused rather than verifying the
/// new one.
#[utoipa::path(
    post,
    path = "/login/verify-email",
    request_body(
        content = VerifyEmailForm,
        content_type = "application/x-www-form-urlencoded",
        description = "The verification token from the email"
    ),
    responses(
        (status = 204, description = "The email address is verified"),
        (status = 400, description = "The verification link is invalid or has expired"),
        (status = 429, description = "Too many attempts; Retry-After says how long to wait")
    ),
    tag = "Authentication"
)]
async fn verify_email_handler(
    State(_state): State<Arc<AppState>>,
    headers: HeaderMap,
    DbConn(mut client): DbConn,
    Form(form): Form<VerifyEmailForm>,
) -> Result<Response, AppError> {
    let ip_key = format!("verify-ip:{}", client_ip(&headers));
    let wait = VERIFY_IP_THROTTLE.wait_left(&ip_key);
    if wait > Duration::ZERO {
        return Ok(too_many_requests(wait));
    }

    let token = form.token.trim();
    if !account::token_is_well_formed(token) {
        VERIFY_IP_THROTTLE.record_failure(&ip_key);
        return Ok(plain_text(StatusCode::BAD_REQUEST, INVALID_VERIFY_LINK));
    }
    let hash = account::token_hash(token);

    let tx = client.transaction().await?;
    let row = tx
        .query_opt(
            include_str!("sql/lock_email_verification_token.sql"),
            &[&hash],
        )
        .await?;
    let Some(row) = row else {
        tx.rollback().await?;
        VERIFY_IP_THROTTLE.record_failure(&ip_key);
        return Ok(plain_text(StatusCode::BAD_REQUEST, INVALID_VERIFY_LINK));
    };
    let user_id: i32 = row.get("user_id");
    let username: Option<String> = row.get("username");
    let token_email: Option<String> = row.get("token_email");
    let current_email: Option<String> = row.get("current_email");
    let matches = match (username, token_email.as_deref(), current_email.as_deref()) {
        (Some(username), Some(token_email), Some(current_email))
            if !token_email.is_empty() && token_email.eq_ignore_ascii_case(current_email) =>
        {
            Some(username)
        }
        _ => None,
    };
    let Some(username) = matches else {
        tx.rollback().await?;
        VERIFY_IP_THROTTLE.record_failure(&ip_key);
        return Ok(plain_text(StatusCode::BAD_REQUEST, INVALID_VERIFY_LINK));
    };

    tx.query_one(include_str!("sql/set_requester.sql"), &[&username])
        .await?;
    let updated = tx
        .execute(include_str!("sql/mark_email_verified.sql"), &[&user_id])
        .await?;
    if updated != 1 {
        return Err(AppError::from(format!(
            "email verification updated {updated} rows for user {user_id}"
        )));
    }
    tx.execute(
        include_str!("sql/delete_user_tokens_purpose.sql"),
        &[&user_id, &"verify_email"],
    )
    .await?;
    tx.commit().await?;

    VERIFY_IP_THROTTLE.record_success(&ip_key);
    info!("Email address verified for user id {user_id}");
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod password_policy_tests {
    use super::*;

    #[test]
    fn the_common_list_is_actually_loaded() {
        // Guards the include_str! and the parser together: a wrong path fails the build, but a
        // parser that quietly skipped everything would not.
        assert!(
            COMMON_PASSWORDS.len() > 9_000,
            "expected the list to be loaded, got {} entries",
            COMMON_PASSWORDS.len()
        );
        assert!(COMMON_PASSWORDS.contains("password123"));
        assert!(COMMON_PASSWORDS.contains("1234567890"));
    }

    #[test]
    fn short_passwords_are_refused() {
        for password in ["", "short", "ninechars"] {
            assert!(
                password_problem(password, "admin").is_some(),
                "{password:?} should have been refused"
            );
        }
        assert!(password_problem("tencharsxx", "admin").is_none());
    }

    #[test]
    fn common_passwords_are_refused_whatever_the_case() {
        for password in ["password123", "PASSWORD123", "Password123", "1234567890"] {
            assert!(
                password_problem(password, "admin").is_some(),
                "{password:?} should have been refused"
            );
        }
    }

    #[test]
    fn a_password_containing_the_username_is_refused() {
        for password in ["admin2026!", "Admin2026!", "the-admin-2026"] {
            assert!(
                password_problem(password, "admin").is_some(),
                "{password:?} should have been refused"
            );
        }
        // a different user's name is not this user's problem
        assert!(password_problem("admin2026!", "someone").is_none());
    }

    #[test]
    fn an_ordinary_password_is_accepted() {
        for password in [
            "correct-horse-battery",
            "Tr0ub4dor & 3",
            "a long passphrase here",
        ] {
            assert!(
                password_problem(password, "admin").is_none(),
                "{password:?} should have been accepted"
            );
        }
    }
}
