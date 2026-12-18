//! Spec 118 T037: `assistantSheetImportLink`, a link an assistant hands its
//! person into one character's sheet import, for a sheet the person has as a
//! file. The same rules as a book's link (spec 107 US5): for that person
//! alone, once, within 30 minutes; and FR-061a: a player's assistant only
//! for that player's own claimed character.

use async_graphql::{Context, Error, Object, Result as GraphQLResult};
use chrono::Utc;
use uuid::Uuid;

use crate::graphql::assistants::PublicOrigin;
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::mcp::directive::mcp;

#[derive(Default)]
pub struct SheetImportLinkQuery;

#[Object]
impl SheetImportLinkQuery {
    /// A link to bring a sheet (a PDF the person has) onto this character in
    /// their own browser. Hand it to the person: it works for them alone,
    /// once, within 30 minutes. For a D&D Beyond character, use
    /// `startDndBeyondImport` instead.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn assistant_sheet_import_link(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<String> {
        let user = authenticated_user(ctx)?;
        let call = ctx
            .data_opt::<crate::mcp::grant::McpCall>()
            .ok_or_else(|| Error::new("Only an assistant asks for an import link."))?
            .clone();
        let state = app_state(ctx)?;
        crate::dndbeyond::graphql::require_sheet_link_allowed(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
        )
        .await?;
        let origin = ctx
            .data_opt::<PublicOrigin>()
            .map(|o| o.0.trim_end_matches('/').to_owned())
            .unwrap_or_default();
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let world_id =
            sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(|_| Error::new("No such character."))?;
        let (token, _) = crate::mcp::import_link::issue_sheet(
            &mut conn,
            call.connection_id,
            call.user_id,
            world_id,
            actor_id,
            Utc::now(),
        )
        .await
        .map_err(|_| Error::new("Failed to make the link"))?;
        Ok(format!(
            "{origin}/world/{world_id}/actor/{actor_id}/import?link={token}"
        ))
    }
}
