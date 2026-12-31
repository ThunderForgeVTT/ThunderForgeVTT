//! Spec 125 (research D4): the image generator as a shareable kind. A
//! connection is a local AI key; its owner is the key's person, and it is
//! live while unrevoked. Ending a share ends its queued jobs in
//! `end_connection_share` itself, so this adapter adds nothing there.

use async_trait::async_trait;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{CONNECTED_WITHIN, jobs};
use crate::connection_refusals;
use crate::sharing::kinds::{Decision, ShareableKind};

/// The kind's name.
pub const KIND: &str = "local_ai";

/// A local AI suite (worker key), shareable.
pub struct LocalAi;

#[async_trait]
impl ShareableKind for LocalAi {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn refusal_kind(&self) -> connection_refusals::Kind {
        connection_refusals::Kind::LocalAi
    }

    async fn owns(
        &self,
        conn: &mut PgConnection,
        user: Uuid,
        connection_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM local_ai_keys
                 WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL) AS "owns!""#,
            connection_id,
            user
        )
        .fetch_one(&mut *conn)
        .await
    }

    async fn is_live(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM local_ai_keys
                 WHERE id = $1 AND revoked_at IS NULL) AS "live!""#,
            connection_id
        )
        .fetch_one(&mut *conn)
        .await
    }

    async fn connection_name(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar!(
            "SELECT name FROM local_ai_keys WHERE id = $1",
            connection_id
        )
        .fetch_optional(&mut *conn)
        .await
    }

    async fn online(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<(bool, Option<String>), sqlx::Error> {
        let row = sqlx::query!(
            r#"SELECT (revoked_at IS NULL
                       AND last_seen_at > now() - make_interval(secs => $2)) AS "online!",
                      reported_model_label
               FROM local_ai_keys WHERE id = $1"#,
            connection_id,
            CONNECTED_WITHIN.num_seconds() as f64,
        )
        .fetch_optional(&mut *conn)
        .await?;
        Ok(row.map_or((false, None), |r| (r.online, r.reported_model_label)))
    }

    async fn references(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar!(
            "SELECT reported_references FROM local_ai_keys WHERE id = $1",
            connection_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map(Option::flatten)
    }

    /// Approved: the job joins the queue now (D7). Declined or lapsed: the
    /// job ends, counting against no limit (D6).
    async fn on_decided(
        &self,
        conn: &mut PgConnection,
        subject_id: Uuid,
        decision: &Decision,
        sharer_name: &str,
    ) -> Result<Vec<Uuid>, sqlx::Error> {
        let moved = match decision {
            Decision::Approved => {
                sqlx::query!(
                    "UPDATE image_generation_jobs SET queued_at = now(), updated_at = now()
                     WHERE id = $1 AND state = 'waiting'",
                    subject_id
                )
                .execute(&mut *conn)
                .await?
                .rows_affected()
                    > 0
            }
            Decision::Declined(reason) => {
                let message = reason
                    .clone()
                    .unwrap_or_else(|| format!("{sharer_name} declined this request."));
                jobs::end(
                    conn,
                    subject_id,
                    &[jobs::WAITING],
                    jobs::DECLINED,
                    Some("declined"),
                    Some(&message),
                    false,
                )
                .await?
            }
            Decision::Lapsed => {
                jobs::end(
                    conn,
                    subject_id,
                    &[jobs::WAITING],
                    jobs::LAPSED,
                    Some("lapsed"),
                    Some(&format!(
                        "{sharer_name} did not decide on this request within a day."
                    )),
                    false,
                )
                .await?
            }
        };
        Ok(if moved { vec![subject_id] } else { Vec::new() })
    }
}

/// A request waiting for its sharer's decision, with what the sharer needs
/// to decide it: the only place a sharer reads an asker's description
/// (FR-050).
#[derive(Debug, Clone)]
pub struct Pending {
    pub id: Uuid,
    pub world_id: Uuid,
    pub world_name: String,
    pub asker_name: String,
    pub target_kind: String,
    pub target_id: Uuid,
    pub target_role: Option<String>,
    pub target_label: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub reference_count: i64,
}

/// The requests awaiting `sharer`'s decision, oldest first.
pub async fn pending_for(
    conn: &mut PgConnection,
    sharer: Uuid,
) -> Result<Vec<Pending>, sqlx::Error> {
    sqlx::query_as!(
        Pending,
        r#"SELECT r.id, r.world_id, w.name AS world_name, r.asker_name, j.target_kind,
                  j.target_id, j.target_role,
                  COALESCE(a.label, l.title, pe.title, tw.name, sc.name, '') AS "target_label!",
                  -- A sheet asked for with no words shows its description.
                  COALESCE(NULLIF(j.prompt, ''), j.subject, '') AS "prompt!",
                  j.negative_prompt, r.created_at,
                  (SELECT count(*) FROM image_generation_references x
                   WHERE x.job_id = j.id) AS "reference_count!"
           FROM shared_requests r
           JOIN connection_shares s ON s.id = r.share_id
           JOIN worlds w ON w.id = r.world_id
           JOIN image_generation_jobs j ON j.id = r.subject_id AND j.shared_request_id = r.id
           LEFT JOIN world_actors a ON j.target_kind IN ('actor', 'actor_sheet') AND a.id = j.target_id
           LEFT JOIN world_lore_entries l ON j.target_kind = 'lore_entry' AND l.id = j.target_id
           LEFT JOIN lore_place_views pv ON j.target_kind = 'place_view' AND pv.id = j.target_id
           LEFT JOIN world_lore_entries pe ON pe.id = pv.lore_entry_id
           LEFT JOIN worlds tw ON j.target_kind = 'world' AND tw.id = j.target_id
           LEFT JOIN scenes sc ON j.target_kind = 'scene' AND sc.scene_id = j.target_id
           WHERE s.sharer_id = $1 AND s.kind = $2 AND r.approval = 'awaiting'
             AND s.ended_at IS NULL
           ORDER BY r.created_at"#,
        sharer,
        KIND
    )
    .fetch_all(&mut *conn)
    .await
}
