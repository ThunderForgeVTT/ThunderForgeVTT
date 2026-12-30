# ThunderForgeVTT Agent Guidelines

## Stack Overview

ThunderForgeVTT is a robust multiplayer virtual tabletop system combining:

- **Backend**: Rust/Axum (HTTP + WebSocket server)
- **Database**: PostgreSQL + sqlx (durable persistence through build-time-checked queries + pub/sub via NOTIFY/LISTEN)
- **Game Engine**: Bevy (WebAssembly, ECS-based simulation and rendering)
- **Frontend**: React + an in-memory world store (UI, real-time sync, optimistic updates)
- **Graphics**: the Bevy engine draws the board; React draws everything around it

This architecture mirrors enterprise multiplayer systems like **Figma** and **PlayCanvas**, where a central server acts as the authority while thick clients handle presentation and optimistic updates.

---

## Core Architectural Principles

### 1. Circular Event-Driven Data Flow

**Never** treat frontend (React) or engine (Bevy) as the final source of truth. Enforce strict circular flow:

```
┌─────────────────────────────────────────────────────────┐
│ 1. USER ACTION (a drawn wall or a Bevy token move)      │
└──────────────┬──────────────────────────────────────────┘
               ↓
┌─────────────────────────────────────────────────────────┐
│ 2. MUTATION (GraphQL mutation sent to Axum)             │
│    Example: upsertToken({ id, x, y, z, label })        │
└──────────────┬──────────────────────────────────────────┘
               ↓
┌─────────────────────────────────────────────────────────┐
│ 3. ADJUDICATION (Server validates + persists)           │
│    • Check permissions, bounds, turn order              │
│    • Persist to PostgreSQL via sqlx                     │
│    • Create WorldEvent delta record                     │
│    • NOTIFY world_events_channel with event_id          │
└──────────────┬──────────────────────────────────────────┘
               ↓
┌─────────────────────────────────────────────────────────┐
│ 4. BROADCAST (Server broadcasts via subscriptions)      │
│    • PostgreSQL NOTIFY fans out via Tokio broadcast     │
│    • WebSocket subscription: worldEventCreated          │
│    • Payload: { id, world_id, event_code, token_event} │
└──────────────┬──────────────────────────────────────────┘
               ↓
┌──────────────┴──────────────┬──────────────────────────┐
│                             │                          │
▼                             ▼                          ▼
BEVY SYNC              WORLD STORE SYNC       (Other clients)
• Receive delta        • Receive delta
• Apply to ECS         • Dispatch into store
• Render canvas        • React re-renders
```

**Key Rule**: Clients always render from server-approved state, never their local optimistic version as final truth.

---

### 2. Isolate React and Bevy from Network

#### For React

- **Do NOT**: Import the GraphQL client in a component, or keep server state
  in component `useState`
- **Do**: Let the world store act as the client's single source of truth
  - The store (`apps/web/src/engine/world/store.ts`) holds tokens, walls,
    lights and shapes in memory, for React and Bevy alike
  - Components dispatch commands into the store and read from it
  - A mutation bridge per kind (`startTokenMutationBridge` and its siblings in
    `apps/web/src/engine/world/sync/`) turns commands into GraphQL mutations
  - An event sync per kind (`startTokenEventSync`) dispatches what the server
    confirmed back into the store
  - Reads the store does not hold (members, invites, an actor's system data)
    are plain GraphQL fetches in a hook that exposes `refetch()`

There is no client-side database. RxDB was removed when it became a paid
product; do not reintroduce it, or anything like it, without raising the
licensing with the project owner first.

```typescript
// ❌ Wrong
export const WallTool = () => {
  const [walls, setWalls] = useState<WorldWall[]>([]);
  const graphql = useGraphQL(); // Tightly coupled!
  const handleDraw = async (wall: WorldWall) => {
    setWalls([...walls, wall]);
    await graphql.mutation(UpsertWall, { wall }); // Network logic in component
  };
};

// ✅ Right
export const WallTool = ({ store }: { store: WorldStore }) => {
  const handleDraw = (wall: WorldWall) => {
    store.dispatch({ type: "create_wall", wall }, "ui"); // Store handles everything
    // Mutation bridge → GraphQL mutation → Server → NOTIFY → every client's store
  };
};
```

#### For Bevy

- **Do NOT**: Spawn WebSocket tasks inside game systems
- **Do**: Abstract network behind a GraphQL client wrapper
  - Engine emits "commands" to a mutation queue
  - Engine listens for "events" from subscription channel
  - ECS systems focus purely on simulation and rendering

```rust
// ❌ Wrong
pub fn handle_input_system(
    query: Query<&Transform, With<Token>>,
    mut websocket: ResMut<WebSocket>, // WebSocket logic in systems!
) {
    if let Some(input) = input_receiver.try_recv() {
        websocket.send_mutation(...).await; // Async in system
    }
}

// ✅ Right
pub fn handle_input_system(
    query: Query<&Transform, With<Token>>,
    mut mutation_queue: ResMut<GraphQLMutationQueue>, // Abstract queue
) {
    if let Some(input) = input_receiver.try_recv() {
        mutation_queue.push(UpsertTokenMutation { ... }); // Enqueue only
    }
}

pub async fn mutation_processor_task(mut mutation_queue: ResMut<GraphQLMutationQueue>) {
    loop {
        if let Some(mutation) = mutation_queue.pop() {
            graphql_client.mutate(mutation).await; // Network in dedicated task
        }
    }
}
```

---

### 3. Axum and Tower Middleware Management

#### ServiceBuilder Pattern

Stack middleware cleanly using `tower::ServiceBuilder`:

```rust
use tower::ServiceBuilder;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

let app = Router::new()
    .route("/graphql", post(graphql_handler))
    .route("/graphql/ws", get(graphql_ws_handler))
    .layer(
        ServiceBuilder::new()
            .layer(TraceLayer::new_for_http())
            .layer(CorsLayer::permissive())
            .into_inner(),
    );
```

Time budgets, load shedding and body caps are not added this way: they are
per route class, below.

#### Load Shedding and Budgets (spec 127, installed)

`thunderforge_server::resilience` holds all of it; `main.rs` only composes
it. The API routes are grouped into classes by `resilience::assemble`, each
class under its own caps, side by side and never nested (a 1 MiB layer
outside a 50 MiB one would cap uploads at 1 MiB):

| Class | Routes | Body | Time | In flight |
|-------|--------|------|------|-----------|
| probe | `/api/healthz`, `/api/readyz` | none | none | never shed |
| ordinary | everything else | 1 MiB | 30 s | shared limit |
| upload | `/graphql`, map import, asset routes, sheet files, upload tickets, the image worker | 50 MiB | 300 s | shared limit |
| long-lived | `/api/ws`, `/mcp` | 1 MiB | none (the socket idle timeout governs) | shared limit |

- **In flight**: one `GlobalConcurrencyLimitLayer` (256,
  `THUNDERFORGE_MAX_IN_FLIGHT`) shared by the classes, behind
  `LoadShedLayer`: a request over it is answered 503 `{"error":"busy"}`
  with `Retry-After: 1` at once, never queued.
- **GraphQL**: `resilience::graphql_request` reads the body (JSON at 1 MiB
  even inside the upload class, multipart at 50 MiB and 8 files), and the
  `Budgets` extension refuses over-deep, over-wide, alias-heavy and
  deeply nested literal queries before they execute, per endpoint
  (`config/graphql-budgets.json`, shared with
  `scripts/check-graphql-contract.mjs`).
- **Sockets**: messages over 1 MiB close that socket with 1009; 64
  subscriptions per socket.
- **CPU-heavy work**: image decodes and Argon2 run through
  `resilience::blocking` (off the async workers, behind semaphores).
- **Panics**: contained per request, socket and loop pass (`panic =
  "unwind"` in the release profile); background loops run under
  `resilience::supervisor`, whose heartbeats feed `/api/healthz`.

Every refusal has a fixed reason and shape
(`specs/127-server-resilience/contracts/refusals.md`) and is counted as
`thunderforge.refusals{reason}`.

**Key Rule**: Drop overloaded requests fast, don't queue them. Better a client sees a 503 and retries than the entire server becomes unresponsive.

---

### 4. Optimistic Updates with Rollback

Since server round-trip latency is 50-200ms, users must see feedback immediately:

#### Bevy Optimistic Updates

```rust
pub fn handle_move_token(
    mut commands: Commands,
    mut query: Query<&mut Transform, With<Token>>,
    mut mutation_queue: ResMut<GraphQLMutationQueue>,
) {
    if let Ok(mut transform) = query.get_single_mut() {
        let old_pos = transform.translation;

        // 1. Update locally (optimistic)
        transform.translation = new_pos;

        // 2. Queue mutation to server
        mutation_queue.push_with_rollback(
            MoveTokenMutation { ... },
            Box::new(move |success: bool| {
                if !success {
                    // Rejection! Rollback to old position
                    transform.translation = old_pos;
                }
            }),
        );
    }
}
```

#### React Optimistic Updates

```typescript
export const handleTokenMove = async (
  store: WorldStore,
  tokenId: string,
  newPos: { x: number; y: number },
) => {
  const before = store.getState().tokens[tokenId];

  // 1. Update locally (optimistic)
  store.dispatch(
    { type: "upsert_token", token: { ...before, ...newPos } },
    "ui",
  );

  // 2. Send mutation to server
  try {
    await graphql.mutate(UpsertTokenMutation, { tokenId, ...newPos });
  } catch (error) {
    // 3. Rollback on rejection
    store.dispatch({ type: "upsert_token", token: before }, "sync");
    showErrorNotification(`Invalid move: ${error.message}`);
  }
};
```

**Key Rule**: Always cache the pre-mutation state. On rejection, restore it immediately.

---

### 5. Base Data vs. Derived Data

Keep GraphQL payloads small by never transmitting calculated values:

#### Example: Token with Buffs

```rust
// Core Model (transmitted over network)
#[derive(Serialize, Deserialize)]
pub struct WorldToken {
    // Base data (always sent)
    pub id: String,
    pub health: i32,
    pub max_health: i32,
    pub strength: i32,
    pub temporary_buff_strength: i32,

    // Derived data (calculated locally, never sent)
    #[serde(skip)]
    pub effective_strength: i32,
    #[serde(skip)]
    pub health_percentage: f32,
}

impl WorldToken {
    pub fn prepare_derived_data(&mut self) {
        self.effective_strength = self.strength + self.temporary_buff_strength;
        self.health_percentage = (self.health as f32 / self.max_health as f32) * 100.0;
    }
}
```

**In Bevy:**

```rust
pub fn calculate_stats_system(mut query: Query<&mut WorldToken>) {
    for mut token in query.iter_mut() {
        token.prepare_derived_data();
    }
}
```

**In React:**

```typescript
const token = store.getState().tokens[id];
token.prepareDerivedData(); // Calculation on client side
return <TokenDisplay strength={token.effectiveStrength} />;
```

**Benefit**: 20-40% reduction in payload size. Consistency guaranteed because both Bevy and React run identical calculation logic.

---

### 6. PostgreSQL NOTIFY/LISTEN as Pub/Sub Backplane

Using PostgreSQL's native NOTIFY/LISTEN eliminates external dependencies and leverages your existing database connection pool.

#### Architecture Diagram

```
┌────────────────────────────────────┐
│  Axum Server Instance #1           │
├────────────────────────────────────┤
│ Tokio LISTEN Task                  │
│ └─ Single PG connection            │
│    LISTEN world_events_channel     │
└────┬─────────────────────────────┬─┘
     │ notification                │
     ↓                             │
┌─────────────────────────┐        │
│ Tokio broadcast::channel│◄───────┘
│ (memory-cheap)          │
└──────┬──────────────────┘
       │ subscribe
       ├──→ WebSocket #1 → Bevy Instance #1
       ├──→ WebSocket #2 → React Browser
       └──→ WebSocket #3 → Bevy Instance #2
```

#### Key Implementation Guidelines

##### What runs today

`spawn_listen_task` in `crates/thunderforge-server/src/network/listener.rs`
polls `world_events` every 100 ms with a cursor (the last id it delivered)
and hands each new row to the per-world router (`thunderforge-pg-sockets`),
which fans it out to the sessions watching that world. `src/pubsub.rs` is
unused scaffolding. Notifications are sent by the
`world_events_notify_trigger` and by `record_world_event_inner_pg` in
`src/world_events.rs`, with the event id as the payload.

##### 1. One LISTEN Connection Wakes the Poll (spec 109 US5)

One `sqlx::postgres::PgListener` per server process listens on
`world_events_channel`. A notification only wakes the poll loop early
(`thunderforge_pg::run_delivery_woken`); the poll still reads the rows, so
the 100 ms timer stays as the net:

```rust
// In its own pool of one, never the request pool.
let mut listener = PgListener::connect_with(&wake_pool).await?;
listener.listen("world_events_channel").await?;
wake.notify_one(); // a (re)connect polls once: notifications sent meanwhile are gone

loop {
    match listener.try_recv().await {
        Ok(Some(_)) => wake.notify_one(), // the payload (the id) is not read
        Ok(None) => wake.notify_one(),    // reconnected: poll once
        Err(_) => break,                  // log once, retry with backoff
    }
}
```

**Why single connection?** PG connections are expensive. Multiplex in process
instead. A notification only reaches a listener connected at that instant, so
it is a wake, never a delivery guarantee: the cursor poll is what makes every
event arrive. A listener that cannot connect logs once and the server keeps
delivering on the timer. Do not add a second listener beside it.

The same connection also listens on `discord_requests` (spec 123): the
Discord companion notifies it when it writes a request, and the wake goes to
the request adjudicator (`discord::requests`) instead of the delivery loop,
which has its own one-second poll as the net. A further channel is another
`listen` on this connection, never a second listener. The companion is a
separate process with its own single listener, on `discord_outcomes` and
`discord_posts`.

##### 2. Respect 8KB Payload Limit

PostgreSQL restricts NOTIFY payloads to 8,000 bytes. Send only the ID:

```rust
// ❌ Wrong: sends the whole event (may exceed 8KB)
sqlx::query!("SELECT pg_notify('world_events_channel', $1)", payload_json)
    .execute(&mut *conn)
    .await?;

// ✅ Right: insert, then notify with the id (always <8KB)
let event_id = sqlx::query_scalar!(
    "INSERT INTO world_events (world_id, event_code, token_event, schema_version,
         created_at, updated_at, created_by, updated_by)
     VALUES ($1, $2, $3, 1, $4, $4, $5, $5)
     RETURNING id",
    world_id, event_code, payload, now, user_id,
)
.fetch_one(&mut *conn)
.await?;

sqlx::query!("SELECT pg_notify('world_events_channel', $1)", event_id.to_string())
    .execute(&mut *conn)
    .await?;
// Readers SELECT the row by id (or by cursor) when they hear about it.
```

##### 3. Handle Dropped Connections

pg_notify is "fire and forget". If a server loses its PG connection, clients miss events:

```rust
// On new WebSocket subscription, fetch missed events
pub async fn setup_websocket_subscription(
    last_event_id: i64,
    pool: &sqlx::PgPool,
    mut pubsub_rx: broadcast::Receiver<WorldEvent>,
) -> impl Stream<Item = WorldEvent> {
    // 1. Fetch all events since last_event_id
    let backlog = query_world_events_since(pool, last_event_id)
        .await
        .unwrap_or_default();

    // 2. Yield backlog first
    let backlog_stream = futures::stream::iter(backlog);

    // 3. Then subscribe to live notifications
    let live_stream = tokio_stream::wrappers::BroadcastStream::new(pubsub_rx);

    // 4. Combine: backlog then live
    backlog_stream.chain(live_stream)
}
```

**Client-side** (Bevy):

```rust
pub async fn subscribe_world_events(
    graphql_client: &GraphQLClient,
    mut last_event_id: i64,
) -> impl Stream<Item = WorldEvent> {
    graphql_client.subscribe(
        WORLD_EVENTS_SUBSCRIPTION,
        json!({ "last_event_id": last_event_id }),
    ).await
}
```

##### 4. Trigger NOTIFY at Database Level (Optional)

Instead of relying on Rust code to NOTIFY, use a PostgreSQL trigger to guarantee consistency:

```sql
-- Create function to fire notification
CREATE OR REPLACE FUNCTION notify_world_event()
RETURNS TRIGGER AS $$
BEGIN
  PERFORM pg_notify(
    'world_events_channel',
    NEW.id::text
  );
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

-- Attach trigger to world_events table
CREATE TRIGGER world_events_notify_trigger
AFTER INSERT ON world_events
FOR EACH ROW
EXECUTE FUNCTION notify_world_event();
```

**Benefit**: Even manual database updates or migrations trigger the backplane automatically.

---

## Local Development Builds

Locally, build for iteration speed, not for size:

- **Engine:** build the wasm engine with the dev profile (`node scripts/build.mjs`, which is dev outside CI, or `wasm-pack build --dev`). A dev build is ~300 MB but incremental; release (`ENGINE_PROFILE=release`: LTO, one codegen unit, wasm-opt) takes minutes and rebuilds from scratch. Build release only to measure size or performance.
- **Frontends:** run `pnpm dev` (Vite with hot module replacement) for apps/web, apps/landing and apps/demo wherever a change can be hot-swapped. Use `vite build` plus `vite preview` only to check the production bundle itself.
- **Server:** `cargo build -p thunderforge` stays dev.

---

## Merging

[When a pull request can merge](docs/CONTRIBUTING.md#when-a-pull-request-can-merge)
is the rule. In short: the maintainer's own branch, up to date with main and
fully committed, can merge once `make ci` passes on that exact commit; anyone
else's waits for green GitHub CI and a review. Either way, each push, pull
request and merge needs the maintainer's own yes.

---

## Common Patterns & Anti-Patterns

### ✅ Do's

- ✅ **Circular Flow**: Every state change flows through server
- ✅ **Optimistic UI**: Update immediately, validate async
- ✅ **Abstract Network**: Engine/UI never see raw WebSockets
- ✅ **Audit Trail**: Store every mutation as WorldEvent
- ✅ **Load Shed**: Drop requests under overload, don't queue
- ✅ **Derived Data**: Calculate stats locally, send only base values
- ✅ **Backpressure**: Single PG LISTEN, multiplex via Tokio broadcast

### ❌ Don'ts

- ❌ **Direct Writes**: Don't let frontend/engine write local state as "truth"
- ❌ **Missing Rollback**: Optimistic updates without rejection handling
- ❌ **Network in Systems**: Don't spawn WebSocket tasks in Bevy systems
- ❌ **Large Payloads**: Don't send derived/cached data over network
- ❌ **Queue Overload**: Don't buffer requests when system is saturated
- ❌ **Multiple LISTEN Connections**: Don't open one PG connection per client
- ❌ **Ignoring 8KB Limit**: Don't send full JSON in NOTIFY without chunking

---

## Implementation Checklist

- [ ] Shared core models (no sqlx/network deps) in `crates/thunderforge-core/src/models/`
- [ ] Adapter layer (database row ↔ Core conversion) in `crates/thunderforge-server/src/adapters.rs`
- [ ] PostgreSQL pub/sub backplane in `crates/thunderforge-server/src/pubsub/`
- [x] Axum load shedding, time and body budgets in `crates/thunderforge-server/src/resilience/` (spec 127)
- [ ] GraphQL mutations for all game actions
- [ ] GraphQL subscriptions for real-time sync
- [ ] Bevy GraphQL client abstraction
- [ ] Bevy optimistic update + rollback system
- [ ] World store, mutation bridges and event sync for every synced kind
- [ ] React optimistic update + rollback hooks
- [ ] `prepareDerivedData()` in all data models
- [ ] Database trigger for NOTIFY on world_events insert
- [ ] Catch-up logic for dropped connections
- [ ] End-to-end test: Action → Mutation → Persist → NOTIFY → Sync

---

## Troubleshooting

### WebSocket Connection Dropped

**Symptom**: Clients see old state after reconnect

**Solution**: Implement catch-up query in subscription setup:

```rust
// On reconnect, query events since last_event_id
let backlog = db.query_world_events_since(last_event_id).await?;
send_backlog_to_client(backlog).await?;
```

### Server Feels Sluggish / Mutation Latency High

**Symptom**: Tokens move slowly, 2+ second delays

**Solution**:

1. Check `/api/healthz` and the `thunderforge.refusals{reason="busy"}` count (load shedding, spec 127)
2. Verify single LISTEN connection (not one per client)
3. Profile sqlx queries for missing indexes (`EXPLAIN ANALYZE` the query text)
4. Add query tracing to identify bottlenecks

### State Conflicts Between Bevy and React

**Symptom**: Engine shows token at (10, 20), frontend shows (15, 25)

**Solution**:

1. Verify both are listening to same `worldEventCreated` subscription
2. Check optimistic rollback logic fires on mutation rejection
3. Ensure schema versions match between engine and frontend
4. Debug: log all mutations and events to trace divergence

### NOTIFY Messages Lost Under Heavy Load

**Symptom**: Occasional state divergence during rapid moves

**Solution**:

1. Increase `broadcast::channel` buffer size: `broadcast::channel(10000)` instead of 1000
2. Reduce GraphQL subscription overhead (check derived data calculations)
3. Profile PG LISTEN loop: ensure no blocking operations
4. Add monitoring: log NOTIFY events vs received events

---

## Related Documentation

- [ADR-000: Durable Objects via GraphQL Event-Driven Sync](docs/adrs/20260501-000-durable_objects_with_graphql_event_driven_sync.md)
- [Implementation Guide](docs/IMPLEMENTATION_GUIDE.md)
- [Core Models](crates/thunderforge-core/src/models/)
- [Server Adapters](crates/thunderforge-server/src/adapters.rs)

---

## References

- [Figma's Multiplayer Technology](https://www.figma.com/blog/how-figmas-multiplayer-technology-works/)
- [Bevy ECS Book](https://bevyengine.org/learn/book/introduction/)
- [PostgreSQL NOTIFY/LISTEN](https://www.postgresql.org/docs/current/sql-notify.html)
- [Axum Web Framework](https://github.com/tokio-rs/axum)
- [Event Sourcing Pattern](https://martinfowler.com/eaaDev/EventSourcing.html)
