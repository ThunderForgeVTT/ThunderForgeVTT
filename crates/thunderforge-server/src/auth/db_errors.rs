//! Spec 127 US2 (audit 3): a database failure on a sign-in path is that
//! request's answer, never a panic.
//!
//! Every `expect` on a pool checkout or query in `auth/` became
//! `.or_db("what")?`: a pool that is exhausted, closed or unreachable
//! answers 503 with status `db_unavailable` (and `Retry-After: 1`, added by
//! [`retry_after`] on the router), anything else 500 `internal_error`,
//! each in the route's own response shape. The lint in `auth/mod.rs`
//! (`clippy::expect_used`) keeps new ones out.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header::RETRY_AFTER};
use axum::response::Response;

use super::types::{AuthSessionResponse, OAuthResponse};
use crate::resilience::refusal::{Refusal, RefusalReason};

/// What a person reads when the database cannot be reached.
pub(crate) const DB_UNAVAILABLE_MESSAGE: &str = "The service is busy. Try again in a moment.";
const INTERNAL_MESSAGE: &str = "Something went wrong. Try again.";

/// The two kinds of database failure a sign-in path can see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DbFailure {
    /// The pool could not give a connection, or the server could not be
    /// reached: retry shortly.
    Unavailable,
    /// Anything else: a defect or a constraint, logged.
    Internal,
}

impl DbFailure {
    pub(crate) fn of(error: &sqlx::Error) -> Self {
        match error {
            sqlx::Error::PoolTimedOut
            | sqlx::Error::PoolClosed
            | sqlx::Error::Io(_)
            | sqlx::Error::Tls(_)
            | sqlx::Error::WorkerCrashed => Self::Unavailable,
            sqlx::Error::Database(db)
                if db.code().is_some_and(|c| {
                    // admin_shutdown, cannot_connect_now, too_many_connections,
                    // query_canceled (a statement budget).
                    matches!(c.as_ref(), "57P01" | "57P03" | "53300" | "57014")
                }) =>
            {
                Self::Unavailable
            }
            _ => Self::Internal,
        }
    }

    fn status(self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "db_unavailable",
                DB_UNAVAILABLE_MESSAGE,
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                INTERNAL_MESSAGE,
            ),
        }
    }
}

/// A route's error shape, built for a database failure.
pub(crate) trait FromDbFailure {
    fn from_db_failure(failure: DbFailure) -> Self;
}

impl FromDbFailure for (StatusCode, Json<AuthSessionResponse>) {
    fn from_db_failure(failure: DbFailure) -> Self {
        let (code, status, message) = failure.status();
        super::sessions::auth_session_error(code, status, message)
    }
}

impl FromDbFailure for (StatusCode, Json<OAuthResponse>) {
    fn from_db_failure(failure: DbFailure) -> Self {
        let (code, status, message) = failure.status();
        super::error_response(code, status, message)
    }
}

impl FromDbFailure for Response {
    fn from_db_failure(failure: DbFailure) -> Self {
        use axum::response::IntoResponse as _;
        let (code, status, message) = failure.status();
        (
            code,
            Json(serde_json::json!({ "status": status, "message": message })),
        )
            .into_response()
    }
}

/// `.or_db("what")` on a database result: the route's error instead of a
/// panic, logged once with what was being done.
pub(crate) trait OrDb<T> {
    fn or_db<E: FromDbFailure>(self, doing: &'static str) -> Result<T, E>;
}

impl<T> OrDb<T> for Result<T, sqlx::Error> {
    fn or_db<E: FromDbFailure>(self, doing: &'static str) -> Result<T, E> {
        self.map_err(|error| {
            let failure = DbFailure::of(&error);
            match failure {
                DbFailure::Unavailable => {
                    // Counted, so a pool that is too small shows on a dashboard.
                    Refusal::new(RefusalReason::DbUnavailable, 0).count();
                    tracing::warn!(doing, error = %error, "database unavailable on a sign-in path");
                }
                DbFailure::Internal => {
                    tracing::error!(doing, error = %error, "database error on a sign-in path");
                }
            }
            E::from_db_failure(failure)
        })
    }
}

/// The route's `db_unavailable` answer for a failure already reduced to a
/// message (the admission check's `Unavailable`), counted like `or_db`'s.
pub(crate) fn unavailable<E: FromDbFailure>(doing: &'static str, message: &str) -> E {
    Refusal::new(RefusalReason::DbUnavailable, 0).count();
    tracing::warn!(
        doing,
        error = message,
        "database unavailable on a sign-in path"
    );
    E::from_db_failure(DbFailure::Unavailable)
}

/// Router layer: a 503 without `Retry-After` gets `Retry-After: 1`.
pub(crate) async fn retry_after(mut response: Response) -> Response {
    if response.status() == StatusCode::SERVICE_UNAVAILABLE
        && !response.headers().contains_key(RETRY_AFTER)
    {
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from_static("1"));
    }
    response
}

/// The 2FA responses share `status` and `message`; the rest stays empty.
macro_rules! status_message_shape {
    ($($ty:ty),* $(,)?) => {$(
        impl FromDbFailure for (StatusCode, Json<$ty>) {
            fn from_db_failure(failure: DbFailure) -> Self {
                type Shape = $ty;
                let (code, status, message) = failure.status();
                (
                    code,
                    Json(Shape {
                        status,
                        message: message.to_string(),
                        ..Default::default()
                    }),
                )
            }
        }
    )*};
}

status_message_shape!(
    super::types::TwoFactorSetupStartResponse,
    super::types::TwoFactorSetupConfirmResponse,
    super::types::TwoFactorVerifyResponse,
    super::types::TwoFactorStatusResponse,
);

impl FromDbFailure for super::two_factor::requirement::EnrolmentAuthorisationError {
    fn from_db_failure(failure: DbFailure) -> Self {
        let (code, status, message) = failure.status();
        Self {
            code,
            status,
            message,
        }
    }
}
