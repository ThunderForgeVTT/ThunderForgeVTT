# Data Model: Server Resilience (spec 127)

Nothing in this spec is persisted: no table, no column, **no migration**.
These are in-process types in a new `crates/thunderforge-server/src/resilience/`
module (and, for the companion, `crates/thunderforge-discord`).

## Surface

Where a panic was contained. Fixed enum; its string is the `surface` label.

`Http` | `Graphql` | `Websocket` | `Mcp` | `Background` | `Blocking` | `Other`

- Set in a thread-local by `Contained` (a future wrapper and a tower layer)
  for the duration of each poll; read by the panic hook. `Other` when no
  wrapper is active (an ad-hoc `tokio::spawn`, a std thread).

## Budget (GraphQL)

Per endpoint, from `config/graphql-budgets.json` (contracts/budgets.md).

| Field | Type | Rule |
|-------|------|------|
| `literal_nesting` | u16 | max bracket depth in raw query text |
| `depth` | u16 | max selection depth, fragments expanded |
| `complexity` | u32 | sum of field costs (1 each) |
| `fields` | u32 | total fields, fragments expanded |
| `aliases` | u16 | total aliased fields |
| `subscriptions` | u16 | per socket, signed-in only |

`Budget::SIGNED_IN` and `Budget::ANONYMOUS`; the handler inserts one into
the request's data; MCP uses `SIGNED_IN`. A request without one is treated
as `ANONYMOUS` (fail closed).

## Refusal

`{ reason: RefusalReason, limit: u64 }` with `RefusalReason` the fixed list
in contracts/refusals.md. Rendered per surface (HTTP JSON, GraphQL error
with `extensions.code = "BUDGET_EXCEEDED"`, WebSocket close/error, feature
error). Each refusal increments `thunderforge.refusals{reason}`.

## LoopName and SupervisedLoop

`LoopName` (fixed enum; string is the `loop` label):

| LoopName | Today | Kind |
|----------|-------|------|
| `session_cleanup` | `session.rs:53` | periodic |
| `lore_sync` | `lore_sync/schedule.rs:120` | periodic |
| `feedback_schedule` | `feedback/schedule.rs:196` | periodic |
| `moderation_standing` | `moderation/standing.rs:600` | periodic |
| `image_generation_sweep` | `image_generation/sweep.rs:27` | periodic |
| `dndbeyond_sweep` | `dndbeyond/sweep.rs:15` | periodic |
| `mcp_ending` | `mcp/ending.rs:91` | periodic |
| `mail_schedule` | `mail/schedule.rs:210` | periodic |
| `presence_sweep` | `main.rs:500` | periodic (60 s) |
| `discord_adjudicator` | `discord/requests.rs:336` | woken loop |
| `dndbeyond_worker` | `dndbeyond/worker.rs:38` | woken loop |
| `event_delivery` | `network/listener.rs:278` | woken loop (already contains a pass) |
| `telemetry_gate` | `telemetry/gate.rs:45` | woken loop |
| `content_hash_backfill` | `storage/backfill.rs:174` | finite: ends `Done`, never restarted, never stalls liveness after `Done` |

`SupervisedLoop` state:

| Field | Meaning |
|-------|---------|
| `name` | `LoopName` |
| `period` | expected gap between heartbeats |
| `stall_after` | `max(3 x period, 120 s)` unless set |
| `last_heartbeat` | `Instant` of the last completed pass or wake |
| `state` | `Running` → (`Failed` on panic-exit or end) → `Restarting{attempt, until}` → `Running`; or `Done` (finite) |
| `failed_since` | `Some(Instant)` while not `Running`; cleared on recovery |
| `logged_failure` | whether "stopped" was logged for the current failure (log once) |

Transitions:

- pass panics → contained, counted (`panics{background}`), loop continues;
  heartbeat not stamped for that pass.
- task ends or panics out → `Failed`, log once, `loop.restarts{loop}` +1,
  `Restarting` with backoff `min(1 s x 2^attempt, 60 s)`.
- next heartbeat after a restart → `Running`, log "recovered" once,
  attempt reset.
- shutdown → every loop told to stop; no restart.

Liveness = no loop with `now - last_heartbeat > stall_after` and no loop
with `failed_since` older than `stall_after`.

## ShutdownToken

One per process, a `tokio::sync::watch<bool>` (no new crate: `tokio-util` is only a dev-dependency of the server crate):
cancelled on the signal; observed by `serve_upgraded`'s forwarder (sends
1012), the supervisor (stops loops), and the startup database wait.

## Companion

`RelayEnd` = `Stopped` | `GatewayClosed`. `Health { gateway: bool,
database: bool }`.
