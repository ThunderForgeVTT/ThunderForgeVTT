//! Where an uploaded sheet is kept (spec 048 FR-031).
//!
//! One file per version, under the player who brought it, so deleting the
//! character deletes exactly its files. The key is derived, never taken from
//! the request, as `feedback::object_key` is.

use diesel::prelude::*;
use uuid::Uuid;

use crate::schema::{brought_characters, sheet_import_versions};

/// The prefix every sheet is stored under. `storage::rustfs` keeps its own
/// copy for its delete rule, and a test pins the two together.
pub const STORAGE_PREFIX: &str = "sheets/";

/// `sheets/{owner}/{character}/{version}.pdf`.
pub fn object_key(owner: Uuid, character: Uuid, version: i32) -> String {
    format!("{STORAGE_PREFIX}{owner}/{character}/{version}.pdf")
}

/// Every file `owner` keeps: the character, the version number and the key.
/// The export packs them (T083); deleting the account deletes them (T085).
pub fn file_keys_of_sync(
    conn: &mut PgConnection,
    owner: Uuid,
) -> QueryResult<Vec<(Uuid, i32, String)>> {
    sheet_import_versions::table
        .inner_join(brought_characters::table)
        .filter(brought_characters::owner_user_id.eq(owner))
        .order((
            brought_characters::created_at.asc(),
            sheet_import_versions::version_no.asc(),
        ))
        .select((
            sheet_import_versions::character_id,
            sheet_import_versions::version_no,
            sheet_import_versions::file_key,
        ))
        .load(conn)
}

/// [`file_keys_of_sync`] through sqlx (spec 109): the same rows, in the
/// same order.
pub async fn file_keys_of(
    conn: &mut sqlx::PgConnection,
    owner: Uuid,
) -> Result<Vec<(Uuid, i32, String)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT v.character_id, v.version_no, v.file_key
         FROM sheet_import_versions AS v
         INNER JOIN brought_characters AS c ON c.id = v.character_id
         WHERE c.owner_user_id = $1
         ORDER BY c.created_at ASC, v.version_no ASC",
        owner,
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.character_id, r.version_no, r.file_key))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_key_is_derived_from_its_owner_character_and_version() {
        let owner = Uuid::from_u128(1);
        let character = Uuid::from_u128(2);
        assert_eq!(
            object_key(owner, character, 3),
            format!("sheets/{owner}/{character}/3.pdf")
        );
    }
}
