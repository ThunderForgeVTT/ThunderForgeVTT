# Contract: Budgets (spec 127)

Starting values. Each GraphQL value is checked by T037 (and T033 for MCP tools) against every
operation the web client ships and every MCP tool's operation; a value
that refuses a real operation is raised, never the operation narrowed.
Environment overrides exist only where an operator could need them.

## GraphQL (one source: `config/graphql-budgets.json`, read by the server with `include_str!` and by `scripts/check-graphql-contract.mjs`)

| Budget | `/graphql` and MCP | `/graphql/public` |
|--------|--------------------|-------------------|
| literal nesting | 32 | 16 |
| depth | 16 | 8 |
| complexity (1 per field) | 1 000 | 200 |
| fields (fragments expanded) | 1 500 | 300 |
| aliases | 50 | 10 |
| subscriptions per socket | 64 | n/a |

The schema's own `limit_depth`/`limit_complexity` are set to the
signed-in values as a backstop.

**Measured (T037, 2026-12-22, `red/T037-measure.log`)**: the 574
operations the web client ships, measured by
`scripts/check-graphql-contract.mjs` with the server's counting rules.
Signed-in maxima: depth 5, complexity and fields 127, aliases 0, literal
nesting 5. The 5 operations sent to `/graphql/public`: depth 3,
complexity and fields 17, aliases 0, literal nesting 3. Every one fits
with room to spare, so no budget was raised. Every MCP tool's operation
fits the signed-in set (T033, `mcp/budget_tests.rs`).

## Bodies and sockets

| Budget | Value | Env |
|--------|-------|-----|
| ordinary body | 1 MiB | `THUNDERFORGE_MAX_BODY_BYTES` |
| upload body (multipart, uploads) | 50 MiB (`MAX_UPLOAD_BYTES`) | none |
| multipart files per request | 8 | none |
| WebSocket message | 1 MiB | none |
| WebSocket frame | 1 MiB | none |

## Time and load

| Budget | Value | Env |
|--------|-------|-----|
| ordinary request | 30 s | `THUNDERFORGE_REQUEST_TIMEOUT_SECS` |
| upload / import / export | 300 s | `THUNDERFORGE_UPLOAD_TIMEOUT_SECS` |
| `/api/ws`, `/mcp` streams | exempt (idle timeout 60 s governs sockets) | n/a |
| in-flight requests | 256 | `THUNDERFORGE_MAX_IN_FLIGHT` |
| concurrent image decodes | 2 | `THUNDERFORGE_IMAGE_DECODES` |
| concurrent Argon2 | available parallelism | none |

## Database sessions (request pool)

| Budget | Value | Env |
|--------|-------|-----|
| `statement_timeout` | 30 s | `THUNDERFORGE_DB_STATEMENT_TIMEOUT_SECS` |
| `idle_in_transaction_session_timeout` | 60 s | `THUNDERFORGE_DB_IDLE_TX_TIMEOUT_SECS` |
| `lock_timeout` | 10 s | `THUNDERFORGE_DB_LOCK_TIMEOUT_SECS` |
| long jobs (`SET LOCAL`) | 300 s statement | none |

## Content

| Budget | Value |
|--------|-------|
| image width/height | 16 384 px |
| image decode allocation | 256 MiB (`THUNDERFORGE_IMAGE_MAX_ALLOC_MB`) |
| PDF object nesting (pre-scan) | 64 |
| PDF form/content walk depth | 32, plus a visited set |
| markdown input | 256 KiB |
| markdown block-quote nesting | 32 |

## Lifecycle

| Budget | Value |
|--------|-------|
| startup database wait | 60 s, backoff 0.5 s doubling to 5 s |
| shutdown deadline | 20 s |
| loop restart backoff | 1 s doubling to 60 s |
| loop `stall_after` | max(3 x period, 120 s) |
