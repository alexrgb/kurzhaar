// spec: REQ-API-A46S
//! Every error has one shape: `{"code": "...", "message": "..."}`.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiError {
    /// The message says which parameter is wrong; it never repeats what was sent.
    BadRequest(&'static str),
    QueryFailed,
    Unauthorized,
    Forbidden,
    NotFound,
    MethodNotAllowed,
    TooManyRequests {
        retry_after: u64,
    },
    Unavailable,
}

/// The body of every error.
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = Error)]
pub(crate) struct Body {
    /// Stable name of the error, for programs.
    #[schema(value_type = String, example = "bad_request")]
    code: &'static str,
    /// What went wrong, for people.
    #[schema(value_type = String)]
    message: &'static str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            ApiError::BadRequest(message) => (StatusCode::BAD_REQUEST, "bad_request", message),
            ApiError::QueryFailed => (
                StatusCode::BAD_GATEWAY,
                "query_failed",
                "the statistics could not be read, try again later",
            ),
            ApiError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "send a valid API key as Authorization: Bearer <key>",
            ),
            ApiError::Forbidden => (
                StatusCode::FORBIDDEN,
                "forbidden",
                "this key does not allow this request",
            ),
            ApiError::NotFound => (StatusCode::NOT_FOUND, "not_found", "not found"),
            ApiError::MethodNotAllowed => (
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed",
            ),
            ApiError::TooManyRequests { .. } => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "too many requests, try again later",
            ),
            ApiError::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "the service cannot check keys right now, try again later",
            ),
        };
        let mut response = (status, Json(Body { code, message })).into_response();
        let retry_after = match self {
            ApiError::TooManyRequests { retry_after } => Some(retry_after),
            ApiError::Unavailable => Some(30),
            _ => None,
        };
        let headers = response.headers_mut();
        if let Some(seconds) = retry_after {
            headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        if self == ApiError::Unauthorized {
            headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}
