# Contract: Refusals (spec 127)

Every budget a request can exceed answers with a clear refusal, never a
panic and never internals. The `reason` is from the fixed list below; it is
also the only value of the `reason` label on `thunderforge.refusals`.

## HTTP

| reason | Status | Body | When |
|--------|--------|------|------|
| `body_size` | 413 | `{"error":"body_size","limit":<bytes>}` | Declared `Content-Length` over the route's cap. A chunked body that crosses the cap mid-stream ends the request with the same status where the response has not started, else the connection closes. |
| `busy` | 503, `Retry-After: 1` | `{"error":"busy"}` | Load shed: the in-flight limit is reached. |
| `timeout` | 503 | `{"error":"timeout"}` | The route class's time budget passed. |
| `db_unavailable` | 503, `Retry-After: 1` | the route's existing error shape with code `db_unavailable` | Pool acquire timed out. Sign-in routes keep `auth_session_error`'s shape (`{ "status": "failure", "code": "db_unavailable", "message": "The service is busy. Try again in a moment." }`). |
| `internal_error` | 500 | `{"error":"internal_error"}` | A panic was contained (`thunderforge.panics`, not `refusals`). |

Probes (`/api/healthz`, `/api/readyz`) are never refused by `busy`,
`timeout` or `body_size`.

## GraphQL (both endpoints, and MCP tool calls)

Refused before execution with HTTP 200 and a standard GraphQL error:

```json
{ "errors": [ { "message": "The query exceeds the depth budget (8).",
                "extensions": { "code": "BUDGET_EXCEEDED",
                                "budget": "depth", "limit": 8 } } ] }
```

| reason / `extensions.budget` | Checked |
|------------------------------|---------|
| `literal_nesting` | on the raw text, before parsing |
| `depth` | after parsing, fragments expanded |
| `complexity` | after parsing |
| `aliases` | after parsing |
| `fields` | after parsing |
| `subscriptions` | on `subscribe` over a socket already at its cap |

MCP returns the same message as a tool error.

## WebSocket

| reason | Behaviour |
|--------|-----------|
| `ws_message` | A frame over the message budget closes that socket with 1009 (message too big); others are unaffected. |
| `subscriptions` | The subscribe is answered with a graphql-ws `error` message carrying the GraphQL error above; the socket stays open. |
| (shutdown) | Every socket receives close code 1012 "server restarting". Not a refusal; not counted. |

## Content

| reason | Where | Caller sees |
|--------|-------|-------------|
| `nesting` | markdown block quotes, PDF objects, PDF form walks, dice (via `fix-dice-limits`) | the feature's existing error with a message naming the nesting budget, e.g. sheet import: "This PDF nests deeper than 64 levels and can't be read." |
| `image_limits` | every image decode | the upload's existing error, "This image is too large to process (max 16384 px per side, 256 MiB decoded)." |

## Fixed `reason` list

`body_size`, `busy`, `timeout`, `db_unavailable`, `literal_nesting`,
`depth`, `complexity`, `aliases`, `fields`, `subscriptions`,
`ws_message`, `nesting`, `image_limits`.
