//! The intake form's mutation, and the operator's queue.
//!
//! # One unauthenticated mutation, and what guards it
//!
//! `submitLegalEnquiry` is the only write in this product that takes prose
//! from somebody with no account. Three things stand between it and abuse, and
//! none of them is optional:
//!
//! 1. **The rate limiter**, keyed on the caller the public transport derives —
//!    the same limiter and the same identity spec 035 uses for anonymous share
//!    reads, so there is one answer to "who is this" rather than two.
//! 2. **Length ceilings on every field**, because a text column with no
//!    ceiling is a way to fill a disk through a contact form.
//! 3. **Refusals that never echo the submission**, so it cannot be made to
//!    reflect arbitrary text back to whoever called it.
//!
//! # Reading is administrators-only, and says so in one place
//!
//! An enquiry contains a name, an address and whatever the person chose to
//! write, which may be a great deal about themselves in a privacy request.
//! Every read here goes through `admin_user`.

use async_graphql::{Context, Enum, Object, Result as GraphQLResult, SimpleObject};
use chrono::Utc;
use uuid::Uuid;

use super::{EnquiryKind, EnquiryStatus, validate};
use crate::graphql::{admin_user, anonymous::caller_id, app_state, share_rate_limit};
use crate::models::LegalEnquiry;

#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(name = "LegalEnquiryKind")]
pub enum GraphQLEnquiryKind {
    Terms,
    Privacy,
}

impl From<GraphQLEnquiryKind> for EnquiryKind {
    fn from(value: GraphQLEnquiryKind) -> Self {
        match value {
            GraphQLEnquiryKind::Terms => EnquiryKind::Terms,
            GraphQLEnquiryKind::Privacy => EnquiryKind::Privacy,
        }
    }
}

#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(name = "LegalEnquiryStatus")]
pub enum GraphQLEnquiryStatus {
    Open,
    Acknowledged,
    Closed,
}

impl From<GraphQLEnquiryStatus> for EnquiryStatus {
    fn from(value: GraphQLEnquiryStatus) -> Self {
        match value {
            GraphQLEnquiryStatus::Open => EnquiryStatus::Open,
            GraphQLEnquiryStatus::Acknowledged => EnquiryStatus::Acknowledged,
            GraphQLEnquiryStatus::Closed => EnquiryStatus::Closed,
        }
    }
}

/// One enquiry, as an administrator sees it.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "LegalEnquiry")]
pub struct GraphQLLegalEnquiry {
    pub id: Uuid,
    pub kind: String,
    pub submitter_name: String,
    pub submitter_contact: String,
    pub subject: String,
    pub body: String,
    pub status: String,
    pub submitted_by: Option<String>,
    pub created_at: String,
    pub handled_by: Option<String>,
    pub handled_at: Option<String>,
    pub resolution_note: Option<String>,
}

impl From<LegalEnquiry> for GraphQLLegalEnquiry {
    fn from(row: LegalEnquiry) -> Self {
        GraphQLLegalEnquiry {
            id: row.id,
            kind: row.kind,
            submitter_name: row.submitter_name,
            submitter_contact: row.submitter_contact,
            subject: row.subject,
            body: row.body,
            status: row.status,
            submitted_by: row.submitted_by.map(|id| id.to_string()),
            created_at: row.created_at.to_string(),
            handled_by: row.handled_by.map(|id| id.to_string()),
            handled_at: row.handled_at.map(|t| t.to_string()),
            resolution_note: row.resolution_note,
        }
    }
}

/// What the form is told after a submission.
///
/// Deliberately carries no id and no row: the person who filed it has no
/// account and no way to read it back, so handing them an identifier would
/// imply a status page that does not exist. What they get is the acknowledgement
/// and the reassurance that a reply goes to the address they gave.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "LegalEnquiryReceipt")]
pub struct GraphQLEnquiryReceipt {
    pub accepted: bool,
    pub message: String,
}

#[derive(Default)]
pub struct LegalEnquiryQuery;

#[Object]
impl LegalEnquiryQuery {
    /// The intake queue, oldest first, narrowable by kind and status.
    /// Administrators only.
    async fn legal_enquiries(
        &self,
        ctx: &Context<'_>,
        kind: Option<GraphQLEnquiryKind>,
        status: Option<GraphQLEnquiryStatus>,
        limit: Option<i32>,
    ) -> GraphQLResult<Vec<GraphQLLegalEnquiry>> {
        let state = app_state(ctx)?;
        let _ = admin_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;

        let kind = kind.map(|kind| EnquiryKind::from(kind).as_db_str());
        let status = status.map(|status| EnquiryStatus::from(status).as_db_str());

        // Oldest first: this is a queue worked front to back, not an audit
        // trail read newest first. The person waiting longest is the one to
        // answer next.
        let rows = sqlx::query_as!(
            LegalEnquiry,
            "SELECT id, kind, submitter_name, submitter_contact, subject, body, status,
                    submitted_by, created_at, handled_by, handled_at, resolution_note
             FROM legal_enquiries
             WHERE ($1::text IS NULL OR kind = $1)
               AND ($2::text IS NULL OR status = $2)
             ORDER BY created_at ASC
             LIMIT $3",
            kind,
            status,
            i64::from(limit.unwrap_or(100)),
        )
        .fetch_all(&mut *conn)
        .await?;

        Ok(rows.into_iter().map(GraphQLLegalEnquiry::from).collect())
    }

    /// How many are open, per kind, so the admin nav can carry a count without
    /// loading the bodies.
    async fn open_legal_enquiry_counts(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<Vec<GraphQLEnquiryCount>> {
        let state = app_state(ctx)?;
        let _ = admin_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;

        let rows = sqlx::query!(
            r#"SELECT kind, COUNT(*) AS "open!" FROM legal_enquiries
               WHERE status = $1
               GROUP BY kind"#,
            EnquiryStatus::Open.as_db_str(),
        )
        .fetch_all(&mut *conn)
        .await?;

        Ok(rows
            .into_iter()
            .map(|row| GraphQLEnquiryCount {
                kind: row.kind,
                open: row.open,
            })
            .collect())
    }
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "LegalEnquiryCount")]
pub struct GraphQLEnquiryCount {
    pub kind: String,
    pub open: i64,
}

#[derive(Default)]
pub struct LegalEnquiryMutation;

#[Object]
impl LegalEnquiryMutation {
    /// File a terms dispute or a privacy request. **Deliberately does not
    /// require an account** — see the module header.
    async fn submit_legal_enquiry(
        &self,
        ctx: &Context<'_>,
        kind: GraphQLEnquiryKind,
        submitter_name: String,
        submitter_contact: String,
        subject: String,
        body: String,
    ) -> GraphQLResult<GraphQLEnquiryReceipt> {
        let state = app_state(ctx)?;

        // Before anything is read or written. An unauthenticated write that
        // validates first is a way to probe validation for free.
        if !share_rate_limit::allow_request(&format!("legal-enquiry:{}", caller_id(ctx))) {
            return Err(async_graphql::Error::new(
                share_rate_limit::rate_limited_message(),
            ));
        }

        let problems = validate(&submitter_name, &submitter_contact, &subject, &body);
        if !problems.is_empty() {
            return Err(async_graphql::Error::new(problems.join(" ")));
        }

        // Recorded when the person happens to be signed in, and absent
        // otherwise. Never required, and never used to decide whether the
        // enquiry is accepted.
        let submitted_by = ctx
            .data_opt::<crate::auth_middleware::AuthenticatedUser>()
            .map(|user| user.user_id);

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;

        sqlx::query!(
            "INSERT INTO legal_enquiries
                 (id, kind, submitter_name, submitter_contact, subject, body, submitted_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            Uuid::now_v7(),
            EnquiryKind::from(kind).as_db_str(),
            submitter_name.trim(),
            submitter_contact.trim(),
            subject.trim(),
            body.trim(),
            submitted_by,
        )
        .execute(&mut *conn)
        .await?;

        Ok(GraphQLEnquiryReceipt {
            accepted: true,
            message: format!(
                "This has been recorded and will be answered at {}.",
                submitter_contact.trim()
            ),
        })
    }

    /// Move an enquiry along, with a note. Administrators only.
    ///
    /// One mutation for both transitions rather than `acknowledge` and
    /// `close`: they differ only in the status written, and two mutations
    /// would be two places for the provenance to be forgotten.
    async fn set_legal_enquiry_status(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        status: GraphQLEnquiryStatus,
        resolution_note: Option<String>,
    ) -> GraphQLResult<GraphQLLegalEnquiry> {
        let state = app_state(ctx)?;
        let admin = admin_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;

        let status = EnquiryStatus::from(status);
        // Returning to `open` clears the provenance, because the constraint
        // holds that a handled row has both a handler and a time — and an
        // enquiry reopened by somebody is not one that was resolved.
        let (handled_by, handled_at) = match status {
            EnquiryStatus::Open => (None, None),
            _ => (Some(admin.user_id), Some(Utc::now().naive_utc())),
        };

        let row = sqlx::query_as!(
            LegalEnquiry,
            "UPDATE legal_enquiries
             SET status = $2, handled_by = $3, handled_at = $4, resolution_note = $5
             WHERE id = $1
             RETURNING id, kind, submitter_name, submitter_contact, subject, body, status,
                       submitted_by, created_at, handled_by, handled_at, resolution_note",
            id,
            status.as_db_str(),
            handled_by,
            handled_at,
            resolution_note,
        )
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| async_graphql::Error::new("There is no such enquiry."))?;

        Ok(GraphQLLegalEnquiry::from(row))
    }
}
