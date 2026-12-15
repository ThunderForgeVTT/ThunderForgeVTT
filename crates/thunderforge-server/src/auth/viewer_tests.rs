//! Spec 105 (R6): a Game Master may read a world as one of its members, and
//! nobody else may; and nothing can be changed while doing it.

use async_graphql::{EmptySubscription, Object, Request, Schema};

use super::*;
use crate::combat::fixtures::table;
use crate::test_support::{insert_test_user, insert_test_world, test_app_state};

fn as_header(user: Uuid) -> ViewAsRequest {
    ViewAsRequest(Some(user))
}

#[test]
fn the_header_reads_only_a_user_id() {
    let id = Uuid::now_v7();
    assert_eq!(
        ViewAsRequest::from_header(Some(&format!(" {id} "))),
        ViewAsRequest(Some(id))
    );
    assert_eq!(
        ViewAsRequest::from_header(Some("nobody")),
        ViewAsRequest(None)
    );
    assert_eq!(ViewAsRequest::from_header(None), ViewAsRequest(None));
}

#[tokio::test]
async fn a_game_master_reads_as_the_member_they_name() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);

    let viewer = viewer_for_sync(&mut conn, t.gm, false, as_header(t.player), t.world_id);

    assert_eq!(
        viewer,
        Viewer {
            user_id: t.player,
            is_admin: false,
            viewing_as: true,
            as_character: None,
        }
    );
    assert!(!viewer.runs_world(&mut conn, t.world_id));
}

#[tokio::test]
async fn a_player_who_sends_the_header_reads_as_themselves() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);

    let viewer = viewer_for_sync(
        &mut conn,
        t.player,
        false,
        as_header(t.stranger),
        t.world_id,
    );
    assert_eq!(viewer, Viewer::caller(t.player, false));

    // Naming the Game Master gets them nothing either.
    let viewer = viewer_for_sync(&mut conn, t.player, false, as_header(t.gm), t.world_id);
    assert_eq!(viewer, Viewer::caller(t.player, false));
}

#[tokio::test]
async fn a_header_naming_someone_outside_the_world_is_ignored() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let outsider = insert_test_user(&mut conn);

    let viewer = viewer_for_sync(&mut conn, t.gm, false, as_header(outsider), t.world_id);
    assert_eq!(viewer, Viewer::caller(t.gm, false));
}

#[tokio::test]
async fn running_another_world_does_not_count() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let other_gm = insert_test_user(&mut conn);
    let _their_world = insert_test_world(&mut conn, other_gm);

    let viewer = viewer_for_sync(&mut conn, other_gm, false, as_header(t.player), t.world_id);
    assert_eq!(viewer, Viewer::caller(other_gm, false));
}

struct Query;

#[Object]
impl Query {
    async fn ping(&self) -> bool {
        true
    }
}

struct Mutation;

#[Object]
impl Mutation {
    async fn touch(&self) -> bool {
        true
    }
}

fn guarded_schema() -> Schema<Query, Mutation, EmptySubscription> {
    Schema::build(Query, Mutation, EmptySubscription)
        .extension(ViewAsGuard)
        .finish()
}

#[tokio::test]
async fn every_mutation_is_refused_while_viewing_as() {
    let schema = guarded_schema();
    let response = schema
        .execute(Request::new("mutation { touch }").data(as_header(Uuid::now_v7())))
        .await;
    assert_eq!(response.errors.len(), 1, "{:?}", response.errors);
    assert_eq!(response.errors[0].message, VIEWING_AS_REFUSAL);
}

#[tokio::test]
async fn reads_go_through_while_viewing_as_and_mutations_without_it() {
    let schema = guarded_schema();
    let read = schema
        .execute(Request::new("{ ping }").data(as_header(Uuid::now_v7())))
        .await;
    assert!(read.errors.is_empty(), "{:?}", read.errors);

    let write = schema
        .execute(Request::new("mutation { touch }").data(ViewAsRequest(None)))
        .await;
    assert!(write.errors.is_empty(), "{:?}", write.errors);
}
