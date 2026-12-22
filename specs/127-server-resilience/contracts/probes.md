# Contract: Probes, shutdown and the companion's health (spec 127)

## `GET /api/healthz` (liveness)

- Never touches the database. Outside load shedding, timeouts and body
  limits.
- `200 ok` while every supervised loop is running and has a heartbeat
  newer than its `stall_after`.
- `503` with `{"stalled":["mail_schedule", ...]}` (names from `LoopName`)
  when any loop has been dead, or without a heartbeat, longer than its
  `stall_after`. A loop that is merely restarting inside its backoff does
  not fail liveness.

## `GET /api/readyz` (readiness)

Unchanged: `SELECT 1` on the pool; 200 or 503. Outside load shedding and
timeouts.

## Shutdown (SIGTERM or Ctrl-C)

1. Stop accepting connections (axum graceful shutdown starts).
2. Every open GraphQL WebSocket receives close code **1012** with reason
   "server restarting"; the web client reconnects and catches up.
3. In-flight HTTP requests may finish until the deadline.
4. Supervised loops are told to stop; finite work in a pass completes or
   is dropped at the deadline.
5. Telemetry is flushed. The process exits within **20 s** of the signal.

## Startup

Before migrations, the server tries the database with backoff for up to
60 s, logging `waiting for the database (attempt N): <error>` once per
attempt at most every 5 s. A signal during the wait exits at once. Past
the window it exits **non-zero** with the last error.

## Discord companion

- `GET /healthz` on `--health-port` (env `DISCORD_HEALTH_PORT`, default
  8081): `200` when the gateway is connected and the database answers,
  `503` otherwise, body `{"gateway":bool,"database":bool}`.
- Exit status: `0` after a requested stop; non-zero when the gateway
  closes on its own.
