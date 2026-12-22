//! Spec 125 (research D16): what the sharer is told. The asker is told
//! through their job (its state and reason), as every spec 112 ending is.

use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{EndReason, ShareRow};
use crate::notices::{self, kind};

async fn world_name(conn: &mut PgConnection, world_id: Uuid) -> Result<String, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
            .fetch_optional(&mut *conn)
            .await?
            .unwrap_or_default(),
    )
}

/// To the sharer: someone asked their generator for something that waits
/// for their decision.
pub async fn shared_request_waiting(
    conn: &mut PgConnection,
    sharer: Uuid,
    request_id: Uuid,
    world_id: Uuid,
    asker_name: &str,
) -> Result<(), sqlx::Error> {
    let world_name = world_name(conn, world_id).await?;
    notices::record(
        conn,
        sharer,
        kind::SHARED_REQUEST_WAITING,
        Some(json!({ "sharedRequestId": request_id, "worldId": world_id })),
        Some(json!({ "worldName": world_name, "askerName": asker_name })),
    )
    .await?;
    Ok(())
}

/// To the sharer: the Game Master stopped their share, or turned sharing
/// off in its world.
pub async fn share_stopped(
    conn: &mut PgConnection,
    sharer: Uuid,
    share: &ShareRow,
    reason: EndReason,
) -> Result<(), sqlx::Error> {
    let world_name = world_name(conn, share.world_id).await?;
    notices::record(
        conn,
        sharer,
        kind::SHARE_STOPPED,
        Some(json!({ "shareId": share.id, "worldId": share.world_id })),
        Some(json!({ "worldName": world_name, "reason": reason.as_str() })),
    )
    .await?;
    Ok(())
}
