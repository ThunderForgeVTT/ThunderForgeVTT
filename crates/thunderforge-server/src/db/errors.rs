//! Spec 109 (R9): what a failed query was, in the terms call sites branch on.
//!
//! Call sites written for Diesel matched `Error::NotFound` and
//! `DatabaseError(UniqueViolation | ForeignKeyViolation | CheckViolation, info)`;
//! sqlx reports the same facts as `RowNotFound` and a SQLSTATE. This is the
//! one place that translation lives, so every converted call site keeps the
//! message it produces today (FR-001; `specs/109-sqlx-cutover/error-sites.md`).

/// A query's failure, classified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The query expected a row and found none.
    NotFound,
    /// SQLSTATE 23505, with the constraint that fired.
    Unique(Option<String>),
    /// SQLSTATE 23503.
    ForeignKey(Option<String>),
    /// SQLSTATE 23514.
    Check(Option<String>),
    /// Anything else: the call site's generic message.
    Other,
}

impl Failure {
    pub fn of(err: &sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => Self::NotFound,
            sqlx::Error::Database(db) => {
                let constraint = db.constraint().map(str::to_owned);
                match db.code().as_deref() {
                    Some("23505") => Self::Unique(constraint),
                    Some("23503") => Self::ForeignKey(constraint),
                    Some("23514") => Self::Check(constraint),
                    _ => Self::Other,
                }
            }
            _ => Self::Other,
        }
    }

    /// The constraint behind a violation, if this is one.
    pub fn constraint(&self) -> Option<&str> {
        match self {
            Self::Unique(c) | Self::ForeignKey(c) | Self::Check(c) => c.as_deref(),
            Self::NotFound | Self::Other => None,
        }
    }

    pub fn is_unique(&self) -> bool {
        matches!(self, Self::Unique(_))
    }
}
