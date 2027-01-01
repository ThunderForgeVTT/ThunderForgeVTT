//! Spec 107: AI assistants through MCP, wired into the app. Everything here
//! is the server crate's (`thunderforge_server::mcp`); this file only hands
//! it the app's schema and routers.

use axum::Router;
use axum::middleware::from_fn_with_state;
use thunderforge_server::state::AppState;

use crate::schema_roots::AppSchema;

/// The API router, with e2e's way to an assistant connection when this is
/// a debug build asked for it (T031); otherwise unchanged.
pub fn with_debug_mint(api_router: Router<AppState>, state: &AppState) -> Router<AppState> {
    match thunderforge_server::mcp::debug_mint::router() {
        Some(mint) => api_router.merge(mint.route_layer(from_fn_with_state(
            state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ))),
        None => api_router,
    }
}

/// `/mcp`, its tools read from this schema's `@mcp` fields (T033).
pub fn assistants(state: &AppState, schema: &AppSchema, port: u16) -> Router {
    let public_origin = std::env::var("THUNDERFORGE_PUBLIC_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| format!("http://localhost:{port}"));
    let mounted = thunderforge_server::mcp::mount::mount(
        state.clone(),
        schema.clone(),
        &schema.sdl(),
        &public_origin,
    )
    .expect("the schema's @mcp fields make a valid set of tools");
    eprintln!(
        "[Server] 🤖 Assistants: {} tools at {}",
        mounted.tool_count,
        thunderforge_server::mcp::mount::PATH
    );
    // The authorisation server beside it (T061): its metadata, `/oauth/*`,
    // and the protected resource's document at the root.
    let router = mounted.router;
    // Spec 127 T018: a route that panics under this layer, in a `panic-probe`
    // build only.
    #[cfg(feature = "panic-probe")]
    let router = router.merge(thunderforge_server::resilience::probe::mcp_router());
    let router = router.merge(thunderforge_server::mcp::oauth::http::router(
        thunderforge_server::mcp::oauth::http::OAuth::new(state.clone(), &public_origin),
    ));
    // Spec 127 US3: `/mcp` is long-lived: the ordinary body cap, no time budget.
    thunderforge_server::resilience::assemble(
        thunderforge_server::resilience::RouteClasses {
            probe: Router::new(),
            ordinary: Router::new(),
            upload: Router::new(),
            long_lived: router,
        },
        &thunderforge_server::resilience::Limits::default(),
    )
    // Spec 127 US1: a tool call's panic is that call's 500, counted as
    // `mcp`.
    .layer(thunderforge_server::resilience::mcp_layer())
}

#[cfg(test)]
mod tests {
    use async_graphql::Schema;
    use thunderforge_server::graphql::SubscriptionRoot;

    use crate::schema_roots::{AppMutationRoot, AppQueryRoot};

    /// `/mcp` and the authorisation server merge without a clashing route:
    /// axum would otherwise refuse to start the server.
    #[test]
    fn the_oauth_routes_sit_beside_mcp() {
        let schema = Schema::build(
            AppQueryRoot::default(),
            AppMutationRoot::default(),
            SubscriptionRoot,
        )
        .data(thunderforge_server::test_support::test_app_state())
        .finish();
        let state = thunderforge_server::test_support::test_app_state();
        let _router = super::assistants(&state, &schema, 3000);
    }

    /// The merged schema, packs included, makes a valid set of tools: what
    /// the server would otherwise find out only when it starts.
    #[test]
    fn the_merged_schema_makes_the_read_tools() {
        let schema = Schema::build(
            AppQueryRoot::default(),
            AppMutationRoot::default(),
            SubscriptionRoot,
        )
        .finish();
        let tools = thunderforge_server::mcp::mount::tool_names(&schema.sdl())
            .expect("the @mcp fields make tools");
        for read in [
            "world",
            "worldActors",
            "actorSheet",
            "worldLoreEntries",
            "loreEntry",
            "worldItems",
            "worldObjectives",
            "scenes",
            "worldCompendiumEntries",
            "worldCollections",
            "assistantWorlds",
            "loreLinkTargets",
        ] {
            assert!(
                tools.iter().any(|t| t == read),
                "{read} is a tool: {tools:?}"
            );
        }
        // 26 reads (T034), 18 writes (T051), the import link (T077), and
        // what testing with a real client found missing (T089): 8 reads,
        // `assistantWorlds` first, and 15 writes (planned rewards and
        // inventory quantities among them); and 12 removals under
        // `content:delete`.
        // Spec 108: 3 reads (previews, upkeep, mentions) and 3 writes
        // (imagery, aliases, mentions made links).
        // Spec 108 US3/US4: the infobox and kinds, secrets revealed, notes.
        // Spec 108 US5: the calendar, dates, pins and the world's places.
        // Spec 108 US5: session recaps.
        // Spec 108's removals under `content:delete`: an alias, a kind, a
        // pin and a recap.
        // Spec 110: the lore image upload ticket.
        // Spec 111: tickets for actors, worlds and scenes (3), their images
        // read (4), a scene's background set (1), and removals under
        // `content:delete` (4: an actor's or a world's image, a lore image,
        // a scene's background).
        // Spec 112: `images:generate`'s six: the status, a job (with its
        // wait), generate, cancel, accept and discard.
        // Spec 113 US1: linking as you write, read (2) and set or undone (2).
        // Spec 113 US2: proposals listed (1) and applied (1).
        // Spec 113 US3: relationships, the graph and types read (3); added,
        // changed, moved, types made, renamed and retired (6); removals
        // under `content:delete` (2).
        // Spec 113 US4: an import's source read (1); pages, recaps and
        // their links brought in (3).
        // Spec 117: six light lore reads (by id, search, index, several,
        // a revision diff, a section) and the edit by quotes; `searchLore`
        // no longer a tool (-1); a link to look at a waiting picture.
        // Spec 118: D&D Beyond import under `characters:write`: a job, its
        // review, an actor's jobs and its link read (4); an import started,
        // accepted and cancelled, and the link set (4). Its US5 and US6: a
        // sheet-import link (1); deleting an actor under `content:delete`
        // (1); an actor's visibility, art lock, availability and player
        // binding under `characters:write`, and its imports read (5).
        // Spec 119 T090: an actor's staged links and the staged content
        // queue, under `world:read` (2).
        for read in ["actorStagedLinks", "stagedContent"] {
            assert!(tools.iter().any(|t| t == read), "{read} is a tool");
        }
        // Spec 121 US7: the Game Master's own assistant adopts, as asked,
        // under `items:write` (2); declining and revisiting stay in the app.
        for adopt in ["adoptStagedContent", "adoptAllStagedContent"] {
            assert!(tools.iter().any(|t| t == adopt), "{adopt} is a tool");
        }
        for decision in ["declineStagedContent", "revisitStagedContent"] {
            assert!(
                tools.iter().all(|t| t != decision),
                "{decision} is the Game Master's, in the app"
            );
        }
        // Spec 121 follow-up: the Game Master's own assistant rolls a
        // character back to before an import, under `characters:write` (1).
        assert!(
            tools.iter().any(|t| t == "rollBackActor"),
            "rollBackActor is a tool"
        );
        // Spec 124 US5: reporting a generated picture (1).
        assert!(
            tools.iter().any(|t| t == "reportGeneratedPicture"),
            "reportGeneratedPicture is a tool"
        );
        // Spec 123: a world's Discord registration, seen and changed (3), and
        // sessions started and ended, post choices, a recap posted to
        // Discord (4), and what a lost Discord role does (1), under
        // `connections:read` and `connections:write`.
        // Spec 125: sharing a generator with a world: a share made, changed
        // and stopped, requests waiting for the sharer approved or declined
        // (5), the sharer's shares and waiting requests read (2), under
        // `images:share`; the world's shares read under `images:generate`
        // (1); and, the Game Master's, sharing allowed in a world and a
        // member's share stopped under `connections:write` (2).
        for share in [
            "shareConnection",
            "myConnectionShares",
            "worldConnectionShares",
            "pendingSharedRequests",
            "setWorldConnectionSharing",
        ] {
            assert!(tools.iter().any(|t| t == share), "{share} is a tool");
        }
        // Spec 126: rules set on an ability or an item and a damage effect's
        // type (4) and an entry marked "needs a ruling" (1) under
        // `items:write`, the mark taken away under `content:delete` (1), and
        // the world's rules coverage read under `world:read` (1).
        for rules in ["setItemRules", "setRulesMark", "worldRulesCoverage"] {
            assert!(tools.iter().any(|t| t == rules), "{rules} is a tool");
        }
        // Spec 129: an actor's reference sheet read, updated, removed
        // and its upload requested (4), a link to a picture reference (1), and
        // a place's views read, added, updated, reordered, removed and their
        // upload requested (6).
        for likeness in ["actorReferenceSheet", "pictureReferenceLink", "placeViews"] {
            assert!(tools.iter().any(|t| t == likeness), "{likeness} is a tool");
        }
        // Spec 132: the Actors gallery read under `world:read` (1) and a
        // character turned into an NPC or back under `characters:write` (1);
        // home towns and factions set, and who belongs to a lore entry (2).
        for actors in [
            "actorsGallery",
            "convertActor",
            "setActorsAffiliation",
            "actorsOfLoreEntry",
        ] {
            assert!(tools.iter().any(|t| t == actors), "{actors} is a tool");
        }
        assert_eq!(tools.len(), 214, "{tools:?}");
    }
}
