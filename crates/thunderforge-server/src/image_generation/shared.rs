//! Spec 125 (research D4): the image generator as a shareable kind. A
//! connection is a local AI key; its owner is the key's person, and it is
//! live while unrevoked. Ending a share ends its queued jobs in
//! `end_connection_share` itself, so this adapter adds nothing there.

use async_trait::async_trait;
use sqlx::PgConnection;
use uuid::Uuid;

use super::CONNECTED_WITHIN;
use crate::connection_refusals;
use crate::sharing::kinds::ShareableKind;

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
}
