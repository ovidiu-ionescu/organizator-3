use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::error::Error as StdError;
use tokio_postgres::Error as PgError;

use lib_axum_organizator::postgres::handle_pg_error_response;

#[derive(Debug)]
pub enum ChatError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    PayloadTooLarge(String),
    /// A database error. The shared handler turns SQLSTATE codes into statuses, including the
    /// 2F002/2F003 refusals the policies and the recipient trigger raise.
    Db(PgError),
    Internal(String),
}

impl ChatError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest(message.into())
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::Forbidden(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }
}

impl From<PgError> for ChatError {
    fn from(error: PgError) -> Self {
        Self::Db(error)
    }
}

impl From<serde_json::Error> for ChatError {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(format!("could not build a response: {error}"))
    }
}

impl From<std::io::Error> for ChatError {
    fn from(error: std::io::Error) -> Self {
        Self::Internal(format!("file storage failed: {error}"))
    }
}

impl From<axum::extract::multipart::MultipartError> for ChatError {
    fn from(error: axum::extract::multipart::MultipartError) -> Self {
        Self::BadRequest(format!("the upload could not be read: {error}"))
    }
}

impl IntoResponse for ChatError {
    fn into_response(self) -> Response {
        match self {
            ChatError::BadRequest(message) => {
                (StatusCode::BAD_REQUEST, Json(json!({ "error": message }))).into_response()
            }
            ChatError::Forbidden(message) => {
                (StatusCode::FORBIDDEN, Json(json!({ "error": message }))).into_response()
            }
            ChatError::NotFound(message) => {
                (StatusCode::NOT_FOUND, Json(json!({ "error": message }))).into_response()
            }
            ChatError::PayloadTooLarge(message) => (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({ "error": message })),
            )
                .into_response(),
            ChatError::Db(error) => {
                // A date filter comes from the query string; Postgres is the parser, and its
                // "invalid datetime format" is the caller's mistake rather than a server fault.
                if matches!(
                    error.code().map(tokio_postgres::error::SqlState::code),
                    Some("22007" | "22008")
                ) {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "error": "the date filter is not a valid date" })),
                    )
                        .into_response();
                }
                // The shared handler already knows which SQLSTATE codes this project raises on
                // purpose; keeping the translation in one place is why it is called here.
                handle_pg_error_response(&error).into_response()
            }
            ChatError::Internal(message) => {
                // The detail stays in the log: it can name paths and database objects.
                tracing::error!("chat server error: {message}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Something went wrong on our end." })),
                )
                    .into_response()
            }
        }
    }
}

impl From<Box<dyn StdError + Send + Sync>> for ChatError {
    fn from(error: Box<dyn StdError + Send + Sync>) -> Self {
        Self::Internal(error.to_string())
    }
}
