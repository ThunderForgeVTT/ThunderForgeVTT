//! The live half of the schema: what a client is told without asking again.
//!
//! `may_watch_world` is the gate every world-scoped stream passes through. It
//! is checked once when the subscription opens, which is the thing to keep in
//! mind when changing it — a stream already running does not re-ask.
//!
//! Spec 051: whether the world's play is paused is asked at both ends. Opening
//! calls `refuse_opening_if_paused` after membership, and every world-scoped
//! stream is wrapped in `until_stream_must_end`, whose tick does re-ask.

use async_graphql::{Context, Result as GraphQLResult, Subscription};
use futures_util::Stream;
use std::time::Duration;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::IntervalStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;

use super::*;
use crate::graphql::session_lifetime::{refuse_opening_if_paused, until_stream_must_end};
use crate::state::AppState;

#[derive(Default)]
pub struct SubscriptionRoot;

/// Whether this subscriber may see this world at all.
///
/// Extracted because it was written once, for `world_events_created`, and
/// then simply not written for `players_online` — which subscribed anyone
/// who could name a world id. Two subscriptions over the same world data
/// must not be able to disagree about who may watch it, and the way to
/// guarantee that is for there to be one check rather than two.
///
/// Answers `false` for every failure — no app state, no session, a pool
/// error, a database error. A subscription is a long-lived grant of
/// access; refusing one because we could not confirm entitlement is the
/// safe direction, and the client's own retry covers the transient case.
async fn may_watch_world(
    ctx: &Context<'_>,
    app_state: &Option<AppState>,
    world_uuid: &Option<uuid::Uuid>,
) -> bool {
    match (app_state, world_uuid) {
        (Some(state), Some(uuid)) => match authenticated_user(ctx) {
            Ok(auth_user) => {
                let user_id = auth_user.user_id;
                let world_uuid = *uuid;
                let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
                    return false;
                };
                require_world_member_pg(&mut conn, user_id, world_uuid)
                    .await
                    .is_ok()
            }
            Err(_) => false,
        },
        _ => false,
    }
}

/// What the refusal log says when the gate refused. Either the world is paused
/// or whether it is could not be read; the error the client receives says
/// which.
const PAUSED_OR_UNCONFIRMED: &str = "play in this world is paused, or could not be confirmed open";

/// Spec 051: the gate's refusal, if it refuses — asked only of a member, so
/// that someone who is not at the table learns nothing about whether it is
/// paused.
async fn opening_refused(
    app_state: &Option<AppState>,
    world_uuid: &Option<uuid::Uuid>,
    membership_ok: bool,
) -> Option<Error> {
    match (app_state, world_uuid) {
        (Some(state), Some(world_id)) if membership_ok => {
            refuse_opening_if_paused(state, *world_id).await.err()
        }
        _ => None,
    }
}

#[Subscription]
impl SubscriptionRoot {
    async fn tick(&self) -> impl Stream<Item = i32> {
        let mut value = 0;
        tokio_stream::StreamExt::map(
            IntervalStream::new(tokio::time::interval(Duration::from_secs(1))),
            move |_| {
                value += 1;
                value
            },
        )
    }

    /// Subscribe to world events (tokens, actors, scenes, etc.)
    ///
    /// Phase 4.9.A.2: Real-time event streaming via PostgreSQL pub/sub backplane
    /// Phase 4.9.A.3: Backpressure handling for lagged subscribers
    ///
    /// All subscribers receive events broadcast from the database listener task.
    /// Events are sent immediately as they are recorded in world_events table.
    ///
    /// If a client falls behind (buffer fills), the subscription will stop receiving
    /// events until it catches up. This is graceful degradation under load.
    async fn world_events_created(
        &self,
        ctx: &Context<'_>,
        world_id: String,
    ) -> impl Stream<Item = Result<GraphQLWorldEvent, Error>> {
        use std::pin::Pin;

        let app_state = ctx.data::<AppState>().ok().cloned();
        let world_uuid = uuid::Uuid::parse_str(&world_id).ok();

        // Authorization: this previously had none at all — any authenticated
        // user could subscribe to any world's events by guessing a world_id,
        // bypassing per-world membership entirely.
        let membership_ok = may_watch_world(ctx, &app_state, &world_uuid).await;
        let paused = opening_refused(&app_state, &world_uuid, membership_ok).await;

        // Collect all validation to happen upfront
        let (has_error, error_msg, rx_opt) = match (&app_state, &world_uuid) {
            (None, _) => (true, "Failed to get app state", None),
            (_, None) => (true, "Invalid world_id format", None),
            (_, _) if !membership_ok => (true, "You must be a member of this world", None),
            (_, _) if paused.is_some() => (true, PAUSED_OR_UNCONFIRMED, None),
            (Some(app_state), Some(world_uuid)) => {
                // This world's channel, not the whole process's. The stream
                // below no longer filters, because nothing else can arrive.
                (
                    false,
                    "",
                    Some(app_state.world_events.subscribe(*world_uuid)),
                )
            }
        };

        // Counted, not logged. A subscription storm is 25 of these inside a
        // second, and the churn test opens 155 — see `subscription_metrics`
        // for why a line each is a way to stop delivery rather than a way to
        // observe it. The refusal keeps its line: it is rare, and it is the
        // one that someone has to be able to find.
        if has_error {
            subscription_metrics::REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "[GraphQL Subscription] 🚫 Refused a subscription to world_id={world_id}: \
                 {error_msg}"
            );
        }

        // Create a combined stream that works for both cases
        // Return type is Pin<Box<dyn Stream>> for type erasure
        // FR-010: whose session this stream belongs to, so it can be ended
        // with that session rather than outliving it. Read here, before the
        // stream is built, because `ctx` does not survive into it.
        let session_id = authenticated_user(ctx).ok().map(|user| user.session_id);
        // Spec 081 FR-005a: who is watching, for the one event a player may
        // not receive. Read here for the same reason as the session.
        let watcher = authenticated_user(ctx)
            .ok()
            .map(|user| (user.user_id, user.is_admin));

        if let Some(rx) = rx_opt {
            // Success case: stream this world's channel. The id is no longer
            // needed to *filter* — the receiver is the filter now — but the
            // lag diagnostic below still names the world it lost events for.
            let world_uuid = world_uuid.unwrap();

            let stream =
                tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(move |result| {
                    match result {
                        Ok(event) => {
                            // No world check. The receiver is this world's
                            // channel, so an event arriving here is ours by
                            // construction — the old
                            // `if event.world_id == world_uuid` was the
                            // per-subscriber half of a fan-out that woke every
                            // client in the process for every event and had
                            // each of them throw away what was not theirs.
                            //
                            // Counted rather than logged: this runs once per
                            // event per subscriber, and `eprintln!` here is a
                            // blocking write on the task that carries the
                            // subscription. See `subscription_metrics`.
                            subscription_metrics::DELIVERED
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            Some(Ok(GraphQLWorldEvent::from(event)))
                        }
                        // The only error `BroadcastStream` yields is
                        // `Lagged(n)`: this receiver fell far enough behind
                        // that the channel overwrote `n` messages it had not
                        // read. Those events are **gone for this client** —
                        // no retry, no backfill, and the stream continues as
                        // if nothing happened.
                        //
                        // Dropping it to `None` is still the right stream
                        // behaviour (ending the subscription would be worse
                        // than missing an event), but it must not be quiet
                        // about *how many*. This previously logged the error
                        // with `{:?}` and no count in the message, which read
                        // as a transient warning rather than "this client's
                        // view of the world is now wrong".
                        //
                        // The client's recovery is the world sync it performs
                        // on open; there is no resync signal on this wire yet,
                        // which is precisely why the log has to be findable.
                        //
                        // Every one of them is counted; the line itself is
                        // capped at one every ten seconds, because a wedged
                        // subscriber lags on every event after the first and
                        // an uncapped line here is a way to stall the very
                        // fan-out it is reporting on.
                        Err(BroadcastStreamRecvError::Lagged(missed)) => {
                            subscription_metrics::LAGGED_EVENTS
                                .fetch_add(missed, std::sync::atomic::Ordering::Relaxed);
                            if subscription_metrics::should_log_lag() {
                                eprintln!(
                                    "[GraphQL Subscription] ⚠️  DROPPED {missed} event(s) for a \
                                     subscriber of world {world_uuid}: it fell behind the \
                                     broadcast buffer. Those events will never be delivered to \
                                     it. (Further lag lines are suppressed for 10s; the running \
                                     total is in the [PubSub] metrics line.)"
                                );
                            }
                            None
                        }
                    }
                });
            // Spec 081 FR-005a: a GM only roll does not reach a player, not
            // even as an id. Whether this watcher runs the world is asked when
            // such an event arrives rather than once at subscribe time, so a GM
            // demoted mid-session stops receiving them; every other event
            // passes without a query (research R1).
            let rolls_state = app_state.clone();
            let stream = Box::pin(futures_util::StreamExt::filter_map(stream, move |item| {
                let state = rolls_state.clone();
                async move {
                    // Spec 088 FR-042: a roll event recorded at or before the
                    // GM's last clear reaches no one, the GM included. Asked
                    // only of roll events, so every other event still passes
                    // without a query.
                    if let (Ok(event), Some(state)) = (&item, &state)
                        && crate::world_events::is_roll_event(event.event_code)
                        && crate::graphql::queries::roll::roll_event_cleared(
                            state,
                            world_uuid,
                            event.created_at,
                        )
                        .await
                    {
                        return None;
                    }
                    // Spec 107: an assistant's write reaches whoever runs the
                    // world, and anyone else only if they may read what was
                    // written; asked only of these events.
                    if let Ok(event) = &item
                        && event.event_code == crate::world_events::EVENT_CODE_ASSISTANT_WROTE
                    {
                        let (state, (user_id, is_admin)) = state.zip(watcher)?;
                        let runs = crate::auth::world_membership::is_dm_of_world(
                            &state, user_id, is_admin, world_uuid,
                        )
                        .await
                        .unwrap_or(false);
                        let reaches = runs
                            || crate::mcp::write_event_sight::reaches_player(
                                &state,
                                user_id,
                                is_admin,
                                world_uuid,
                                event.token_event.as_ref().map(|json| &json.0),
                            )
                            .await;
                        return reaches.then_some(item);
                    }
                    // Spec 113 (research R1): a lore event reaches whoever runs
                    // the world; anyone else when it is not GM-only, or when
                    // they may see every entry it names. Asked only of GM-only
                    // lore events, so the rest pass without a query.
                    if let Ok(event) = &item
                        && event.event_code == crate::world_events::EVENT_CODE_LORE_CHANGED
                    {
                        let payload = event.token_event.as_ref().map(|json| &json.0);
                        if !crate::lore_events::is_gm_only(payload) {
                            return Some(item);
                        }
                        let (state, (user_id, is_admin)) = state.zip(watcher)?;
                        let runs = crate::auth::world_membership::is_dm_of_world(
                            &state, user_id, is_admin, world_uuid,
                        )
                        .await
                        .unwrap_or(false);
                        if runs {
                            return Some(item);
                        }
                        let mut conn = crate::db::acquire(&state.pg).await.ok()?;
                        let reaches = crate::lore_events::reaches_player(
                            &mut conn, user_id, is_admin, payload,
                        )
                        .await;
                        return reaches.then_some(item);
                    }
                    let withheld = match &item {
                        Ok(event) => !crate::world_events::roll_event_reaches(
                            event.event_code,
                            event.token_event.as_ref().map(|json| &json.0),
                            false,
                        ),
                        Err(_) => false,
                    };
                    if !withheld {
                        return Some(item);
                    }
                    let sees = match (state, watcher) {
                        (Some(state), Some((user_id, is_admin))) => {
                            crate::auth::world_membership::is_dm_of_world(
                                &state, user_id, is_admin, world_uuid,
                            )
                            .await
                            .unwrap_or(false)
                        }
                        _ => false,
                    };
                    sees.then_some(item)
                }
            }));
            // A stream whose session ends, ends — and so does one whose world
            // an operator pauses. See `session_lifetime`: the membership check
            // above runs once, which is right for membership and was wrong for
            // revocation.
            let live = match (app_state, session_id) {
                (Some(state), Some(session_id)) => Pin::new(Box::new(until_stream_must_end(
                    state, session_id, world_uuid, stream,
                )))
                    as Pin<Box<dyn Stream<Item = Result<GraphQLWorldEvent, Error>> + Send>>,
                _ => Pin::new(Box::new(stream))
                    as Pin<Box<dyn Stream<Item = Result<GraphQLWorldEvent, Error>> + Send>>,
            };
            // Counted open from here until the stream is dropped, however
            // that happens. See `subscription_metrics::OPEN`.
            Box::pin(subscription_metrics::OpenSubscription::begin().hold(live))
                as Pin<Box<dyn Stream<Item = Result<GraphQLWorldEvent, Error>> + Send>>
        } else {
            // Error case: single error item. A pause keeps its own error, so
            // the client reads `WORLD_PLAY_PAUSED` rather than a sentence.
            let error = paused.unwrap_or_else(|| Error::new(error_msg));
            let stream = tokio_stream::iter(vec![Err(error)]).filter_map(Some);
            Pin::new(Box::new(stream))
                as Pin<Box<dyn Stream<Item = Result<GraphQLWorldEvent, Error>> + Send>>
        }
    }

    /// Spec 028 (T086): receive WebRTC signaling addressed to this session.
    ///
    /// The stream **is** the registration. It begins when this subscription
    /// is established and ends when it drops, which is what confines peer
    /// connections to the session (FR-050) without a cleanup job that could
    /// be skipped on a crash.
    ///
    /// `sessionId` is a deliberate, minimal extension to the contract's SDL:
    /// a client cannot be reachable without naming the address it wants to be
    /// reachable at, and `PeerSignal` carries no field that could tell it one.
    /// The server treats the value as opaque and forgets it on disconnect.
    async fn peer_signals(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
        session_id: String,
    ) -> impl Stream<Item = Result<crate::peer_signaling::GraphQLPeerSignal, Error>> {
        crate::peer_signaling::peer_signals_stream(ctx, world_id, session_id).await
    }

    /// Spec 036 US3a: take this account's play field, and hold it for as long
    /// as this stream is open.
    ///
    /// Subscribing *is* claiming, the way `peer_signals` registration is
    /// itself the grant of reachability — see `mutations_play_field.rs` for
    /// why a mutation could not do this. Yields the claim as it stands after
    /// taking it, then every time it moves, including `null` for nobody.
    async fn play_field(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
        client_id: String,
    ) -> impl Stream<
        Item = Result<Option<crate::graphql::mutations_play_field::GraphQLPlayFieldClaim>, Error>,
    > {
        crate::graphql::mutations_play_field::play_field_stream(ctx, world_id, client_id).await
    }

    /// Subscribe to player presence changes (Phase 4.9.B.3)
    ///
    /// Streams updates when players connect, disconnect, or change scenes.
    /// Returns current list of all online players in the world.
    async fn players_online(
        &self,
        ctx: &Context<'_>,
        world_id: String,
    ) -> impl Stream<Item = Result<GraphQLPlayersOnlineList, Error>> {
        use std::pin::Pin;

        let app_state = ctx.data::<AppState>().ok().cloned();
        let world_uuid = uuid::Uuid::parse_str(&world_id).ok();

        // The same gate `world_events_created` uses, which this subscription
        // did not have: it accepted anyone who could name a world id. Harmless
        // only for as long as the payload below stays empty — which is exactly
        // the kind of "safe because unfinished" that stops being true the day
        // someone finishes it.
        let membership_ok = may_watch_world(ctx, &app_state, &world_uuid).await;
        let paused = opening_refused(&app_state, &world_uuid, membership_ok).await;

        let (has_error, error_msg, rx_opt) = match (&app_state, &world_uuid) {
            (None, _) => (true, "Failed to get app state", None),
            (_, None) => (true, "Invalid world_id format", None),
            (_, _) if !membership_ok => (true, "You must be a member of this world", None),
            (_, _) if paused.is_some() => (true, PAUSED_OR_UNCONFIRMED, None),
            (Some(app_state), Some(_)) => (false, "", Some(app_state.presence_sender.subscribe())),
        };

        // Same reasoning as `world_events_created`: counted, not logged, and
        // only the refusal is worth a line. See `subscription_metrics`.
        if has_error {
            subscription_metrics::REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "[GraphQL Subscription] 🚫 Refused a presence subscription to \
                 world_id={world_id}: {error_msg}"
            );
        }

        // FR-010, same as `world_events_created`.
        let session_id = authenticated_user(ctx).ok().map(|user| user.session_id);

        if let (Some(rx), Some(world_id_uuid)) = (rx_opt, world_uuid) {
            // Success case: emit presence notifications
            // Note: This is a simple implementation that emits on each presence event.
            // In production, you'd query the DB to get the full player list on each event.
            let stream =
                tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(move |result| {
                    match result {
                        Ok(_presence_event) => {
                            subscription_metrics::DELIVERED
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            // Still a stub. When this is wired up, read it
                            // from `AppState::presence` — presence lives in
                            // memory now, and the `players_online` table is
                            // no longer written on each heartbeat. A helper
                            // that queried that table used to sit below this
                            // file, marked `#[allow(dead_code)]` and waiting
                            // for a resolver; it was removed rather than left
                            // pointing at a table nothing fills.
                            Some(Ok(GraphQLPlayersOnlineList {
                                world_id: world_id_uuid,
                                players: vec![],
                            }))
                        }
                        // Same as the world-event stream above: `Lagged(n)`
                        // means n presence updates were overwritten before
                        // this subscriber read them. Less costly than a lost
                        // world event — presence is a snapshot, and the next
                        // update supersedes the ones missed — but the count
                        // is still the difference between "a blip" and "this
                        // client is minutes stale".
                        Err(BroadcastStreamRecvError::Lagged(missed)) => {
                            subscription_metrics::LAGGED_EVENTS
                                .fetch_add(missed, std::sync::atomic::Ordering::Relaxed);
                            if subscription_metrics::should_log_lag() {
                                eprintln!(
                                    "[GraphQL Subscription] ⚠️  DROPPED {missed} presence \
                                     update(s) for a subscriber: it fell behind the broadcast \
                                     buffer."
                                );
                            }
                            None
                        }
                    }
                });
            let live = match (app_state, session_id) {
                (Some(state), Some(session_id)) => Pin::new(Box::new(until_stream_must_end(
                    state,
                    session_id,
                    world_id_uuid,
                    stream,
                )))
                    as Pin<Box<dyn Stream<Item = Result<GraphQLPlayersOnlineList, Error>> + Send>>,
                _ => Pin::new(Box::new(stream))
                    as Pin<Box<dyn Stream<Item = Result<GraphQLPlayersOnlineList, Error>> + Send>>,
            };
            // Same as `world_events_created`.
            Box::pin(subscription_metrics::OpenSubscription::begin().hold(live))
                as Pin<Box<dyn Stream<Item = Result<GraphQLPlayersOnlineList, Error>> + Send>>
        } else {
            // Error case: single error item, a pause keeping its own.
            let error = paused.unwrap_or_else(|| Error::new(error_msg));
            let stream = tokio_stream::iter(vec![Err(error)]).filter_map(Some);
            Pin::new(Box::new(stream))
                as Pin<Box<dyn Stream<Item = Result<GraphQLPlayersOnlineList, Error>> + Send>>
        }
    }

    /// Spec 112: one picture job of the signed-in person's, on each change;
    /// ends after it reaches a final state.
    async fn image_generation_job_updated(
        &self,
        ctx: &Context<'_>,
        job_id: uuid::Uuid,
    ) -> impl Stream<Item = GraphQLResult<crate::image_generation::graphql::ImageGenerationJob>>
    {
        use std::pin::Pin;
        type Boxed = Pin<
            Box<
                dyn Stream<
                        Item = GraphQLResult<crate::image_generation::graphql::ImageGenerationJob>,
                    > + Send,
            >,
        >;
        let opened = async {
            let state = ctx.data::<AppState>()?.clone();
            let user = authenticated_user(ctx)?;
            crate::image_generation::accept::own_job(
                &state,
                user.user_id,
                job_id,
                "graphql.imageGenerationJobUpdated",
            )
            .await?;
            GraphQLResult::Ok((state, user.user_id))
        };
        match opened.await {
            Ok((state, user_id)) => Box::pin(crate::image_generation::graphql::job_updates(
                state, user_id, job_id,
            )) as Boxed,
            Err(refusal) => Box::pin(tokio_stream::iter(vec![Err(refusal)])) as Boxed,
        }
    }

    /// Spec 118: one D&D Beyond import of the signed-in person's, on each
    /// change; ends after it reaches a final state.
    async fn dnd_beyond_import_job_updated(
        &self,
        ctx: &Context<'_>,
        job_id: uuid::Uuid,
    ) -> impl Stream<Item = GraphQLResult<crate::dndbeyond::graphql::DndBeyondImportJob>> {
        use std::pin::Pin;
        type Boxed = Pin<
            Box<
                dyn Stream<Item = GraphQLResult<crate::dndbeyond::graphql::DndBeyondImportJob>>
                    + Send,
            >,
        >;
        let opened = async {
            let state = ctx.data::<AppState>()?.clone();
            let user = authenticated_user(ctx)?;
            GraphQLResult::Ok((state, user.user_id))
        };
        match opened.await {
            Ok((state, user_id)) => Box::pin(crate::dndbeyond::graphql::job_updates(
                state, user_id, job_id,
            )) as Boxed,
            Err(refusal) => Box::pin(tokio_stream::iter(vec![Err(refusal)])) as Boxed,
        }
    }

    /// Subscribe to actor system data changes (D&D 5e, Pathfinder, CoC, etc.)
    ///
    /// PHASE D.2 STUB: This subscription will stream actor system data updates
    /// from the pg_notify backplane when client subscribes.
    /// Full implementation pending async database driver integration.
    ///
    /// For now, returns a tick stream that can be tested.
    async fn world_actor_system_data_updated(
        &self,
        ctx: &Context<'_>,
        world_id: String,
        game_system_id: String,
    ) -> impl Stream<Item = GraphQLResult<GraphQLActorSystemDataEvent>> {
        use std::pin::Pin;
        type Boxed = Pin<Box<dyn Stream<Item = GraphQLResult<GraphQLActorSystemDataEvent>> + Send>>;

        // Spec 051: world-scoped by its argument, so it opens only for a
        // member of a world that is not paused, and ends with a pause, like
        // the other four. It had no membership check at all before.
        let app_state = ctx.data::<AppState>().ok().cloned();
        let world_uuid = uuid::Uuid::parse_str(&world_id).ok();
        let membership_ok = may_watch_world(ctx, &app_state, &world_uuid).await;
        if let Some(refusal) = opening_refused(&app_state, &world_uuid, membership_ok).await {
            return Box::pin(tokio_stream::iter(vec![Err(refusal)])) as Boxed;
        }
        let session_id = authenticated_user(ctx).ok().map(|user| user.session_id);
        let (Some(state), Some(world_uuid), Some(session_id), true) =
            (app_state, world_uuid, session_id, membership_ok)
        else {
            let refusal = Error::new("You must be a member of this world");
            return Box::pin(tokio_stream::iter(vec![Err(refusal)])) as Boxed;
        };

        // STUB: Return a placeholder stream
        // In production, this would listen to pg_notify and stream real events
        let game_system_id = game_system_id.clone();
        let stub = tokio_stream::StreamExt::map(
            IntervalStream::new(tokio::time::interval(Duration::from_secs(10))),
            move |_| {
                Ok(GraphQLActorSystemDataEvent {
                    id: uuid::Uuid::new_v4(),
                    actor_id: uuid::Uuid::new_v4(),
                    // Echoed back from the subscription's own argument. The
                    // stub used to hardcode a system id here, which is both a
                    // wrong answer for every other system and a thing shared
                    // server code may not say (FR-029).
                    game_system_id: game_system_id.clone(),
                    event_type: "UPDATE".to_string(),
                    ability_data: None,
                    resource_data: None,
                    proficiency_data: None,
                    trait_data: None,
                    spell_data: None,
                    updated_at: chrono::Local::now().naive_utc(),
                })
            },
        );
        Box::pin(until_stream_must_end(state, session_id, world_uuid, stub)) as Boxed
    }
}
