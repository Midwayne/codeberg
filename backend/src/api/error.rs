use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug)]
pub(crate) struct Error(pub(crate) u16, pub(crate) &'static str);
pub(crate) type Result<T> = std::result::Result<T, Error>;

pub(crate) const INVALID: Error = Error(400, "INVALID_ARGS");
pub(crate) const MISSING: Error = Error(404, "NOT_FOUND");
pub(crate) const FORBIDDEN: Error = Error(403, "FORBIDDEN");

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => MISSING,
            std::io::ErrorKind::PermissionDenied => FORBIDDEN,
            _ => Error(500, "IO_ERROR"),
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0).unwrap();
        let body = json!({
            "ok": false,
            "code": self.1,
            "message": self.1.to_lowercase().replace('_', " "),
        });

        (status, Json(body)).into_response()
    }
}
