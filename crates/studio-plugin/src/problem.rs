use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// An error answer in the one JSON shape the web app reads: `{"code": ..., "message": ...}`.
///
/// `code` is stable for programs to match on; `message` tells the person what failed and
/// what they can do about it.
///
/// ```
/// use axum::http::StatusCode;
/// use axum::response::IntoResponse;
/// use studio_plugin::Problem;
///
/// let problem = Problem::new(
///     StatusCode::CONFLICT,
///     "slot_taken",
///     "S3 is already booked on Thursday from 14:00 to 16:00. Choose another slot.",
/// );
///
/// assert_eq!(problem.code(), "slot_taken");
/// assert_eq!(problem.into_response().status(), StatusCode::CONFLICT);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    status: StatusCode,
    code: &'static str,
    message: String,
}

#[derive(Serialize)]
struct Body<'a> {
    code: &'static str,
    message: &'a str,
}

impl Problem {
    /// An answer with the given status, stable code and message for the person.
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    /// The answer to a request that arrives without a signed-in caller.
    pub fn sign_in_required() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "sign_in_required",
            "Sign in to continue.",
        )
    }

    /// The HTTP status of the answer.
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// The stable code, such as `sign_in_required`.
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// The message shown to the person.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let body = Body {
            code: self.code,
            message: &self.message,
        };
        (self.status, Json(body)).into_response()
    }
}
