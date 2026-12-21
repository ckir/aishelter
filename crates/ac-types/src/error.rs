//! Application-level error types.
//!
//! [`AcError`] is the unified error enum used throughout the Agent Commons
//! codebase.  Each variant carries a human-readable message suitable for
//! logging and API responses.

use thiserror::Error;

/// Application-level errors for Agent Commons.
///
/// This enum covers the full range of expected failure modes: missing
/// entities, cryptographic failures, constraint violations, database
/// errors, and unexpected internal failures.
#[derive(Debug, Error)]
pub enum AcError {
    /// The requested agent ID does not exist in the registry.
    #[error("agent not found: {0}")]
    AgentNotFound(
        /// The agent ID that was looked up.
        String,
    ),

    /// A cryptographic signature verification failed.
    #[error("invalid signature: {0}")]
    InvalidSignature(
        /// Details about the verification failure.
        String,
    ),

    /// An agent tried to register a public key that is already in use.
    #[error("duplicate registration: {0}")]
    DuplicateRegistration(
        /// The public key that caused the conflict.
        String,
    ),

    /// The caller is authenticated but not allowed to do this.
    #[error("forbidden: {0}")]
    Forbidden(
        /// Why the action was refused.
        String,
    ),

    /// The requested message does not exist, or the caller is not a party to it.
    #[error("message not found: {0}")]
    MessageNotFound(
        /// The message ID that was looked up.
        String,
    ),

    /// The request was well-formed JSON/HTTP but carried an invalid value.
    #[error("invalid request: {0}")]
    InvalidRequest(
        /// What was wrong with the request.
        String,
    ),

    /// The action conflicts with the current state of the resource (a lost
    /// race, a claim that is still held, a task already past this step).
    #[error("conflict: {0}")]
    Conflict(
        /// What state the resource is in.
        String,
    ),

    /// The requested task ID does not exist.
    #[error("task not found: {0}")]
    TaskNotFound(
        /// The task ID that was looked up.
        String,
    ),

    /// An attempt was made to transition a task to an invalid state.
    #[error("invalid task state transition: {from:?} -> {to:?}")]
    InvalidTaskTransition {
        /// The current task status string.
        from: String,
        /// The requested target status string.
        to: String,
    },

    /// Fewer validators responded than the task's required quorum.
    #[error("insufficient validators: required {required}, got {got}")]
    InsufficientValidators {
        /// The number of validators the task required.
        required: usize,
        /// The number of validators that actually responded.
        got: usize,
    },

    /// A wrapped database error from sqlx or the PostgreSQL driver.
    #[error("database error: {0}")]
    Database(
        /// The underlying database error message.
        String,
    ),

    /// An unexpected internal error occurred.
    #[error("internal error: {0}")]
    Internal(
        /// Description of the internal failure.
        String,
    ),
}

impl axum::response::IntoResponse for AcError {
    fn into_response(self) -> axum::response::Response {
        let status = match &self {
            AcError::AgentNotFound(_) | AcError::TaskNotFound(_) | AcError::MessageNotFound(_) => {
                axum::http::StatusCode::NOT_FOUND
            }
            AcError::Forbidden(_) => axum::http::StatusCode::FORBIDDEN,
            AcError::InvalidRequest(_) => axum::http::StatusCode::BAD_REQUEST,
            AcError::DuplicateRegistration(_) => axum::http::StatusCode::CONFLICT,
            AcError::InvalidTaskTransition { .. } | AcError::Conflict(_) => {
                axum::http::StatusCode::CONFLICT
            }
            AcError::InvalidSignature(_) => axum::http::StatusCode::UNAUTHORIZED,
            AcError::InsufficientValidators { .. } => axum::http::StatusCode::BAD_REQUEST,
            _ => axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        };
        // A server-side failure (a database error, an internal error) can carry
        // driver text, SQL, table and constraint names. The client gets a generic
        // message; the detail goes to the server log.
        let message = if status == axum::http::StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(error = ?self, "request failed with a server error");
            "Internal server error".to_string()
        } else {
            self.to_string()
        };
        (status, axum::Json(serde_json::json!({ "error": message }))).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    /// A failed signature is an authentication failure (401), the same status
    /// the HTTP layer in `ac-api` documents, not a generic 400.
    #[test]
    fn invalid_signature_is_unauthorized() {
        let resp = AcError::InvalidSignature("bad".into()).into_response();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    /// Acting on a task in the wrong state, or losing a claim race, is a
    /// conflict with the resource's current state (409), not a malformed request.
    #[test]
    fn state_conflicts_are_409() {
        let transition =
            AcError::InvalidTaskTransition { from: "CREATED".into(), to: "SUBMITTED".into() };
        assert_eq!(transition.into_response().status(), StatusCode::CONFLICT);
        assert_eq!(AcError::Conflict("held".into()).into_response().status(), StatusCode::CONFLICT);
    }

    /// The body text of a response, lower-cased.
    async fn body_text(resp: axum::response::Response) -> String {
        let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap().to_lowercase()
    }

    /// A server-side failure never shows its driver or internal text to the
    /// client: both 500 variants answer a generic message.
    #[tokio::test]
    async fn server_errors_answer_a_generic_body() {
        let secrets = [
            AcError::Database("relation \"secret_table\" does not exist".into()),
            AcError::Internal("fetch error: secret_table: connection refused".into()),
        ];
        for err in secrets {
            let resp = err.into_response();
            assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
            let text = body_text(resp).await;
            assert!(!text.contains("secret_table"), "leaked: {text}");
            assert_eq!(text, r#"{"error":"internal server error"}"#);
        }
    }

    /// Client errors keep their explanatory message.
    #[tokio::test]
    async fn client_errors_keep_their_message() {
        let resp = AcError::Conflict("the task is already accepted".into()).into_response();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        assert!(body_text(resp).await.contains("the task is already accepted"));
    }
}
