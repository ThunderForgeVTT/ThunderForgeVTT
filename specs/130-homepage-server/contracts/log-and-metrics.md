# Contract: log and metrics

## Access log

One JSON object per line on standard output for each request on the public
port, except `/healthz`. Names and types are those of today's `landing_json`.

| Field | Value |
|---|---|
| `time` | ISO 8601 |
| `method` | request method |
| `path` | path without the query |
| `status` | number |
| `bytes` | body bytes sent |
| `request_time` | seconds, to the end of the body |
| `cache` | `X-Cache` value under `/gh/`, otherwise empty |
| `referrer_origin` | scheme and host of the referrer, or empty |

Never logged: an address, a forwarded address, a user agent, a query, a
cookie, or the rest of the referrer. A request that is cut off is logged with
the bytes sent until then.

The server's own messages are JSON on standard error, with `level` and no
`status`.

## Metrics

`GET /metrics` on port 9113, Prometheus text. The public port answers 404 for
it, and the public service does not expose 9113.

| Name | Type | Labels |
|---|---|---|
| `landing_http_requests_total` | counter | `class`: `2xx`, `3xx`, `4xx`, `5xx` |
| `landing_http_requests_in_flight` | gauge | |
| `landing_connections_open` | gauge | |
| `landing_github_requests_total` | counter | `outcome`: `ok`, `refused`, `failed`, `timeout` |
| `landing_github_credential` | gauge | `kind`: `app`, `token`, `none`; 1 for the one in use |

Labels come from these fixed lists. A path is never a label.

## Dashboard and alerts

| Today | New, read beside it |
|---|---|
| `nginx_up` | `up` of the pod's metrics target |
| `nginx_http_requests_total` | `landing_http_requests_total` |
| `nginx_connections_active` | `landing_connections_open` |
| `nginx_connections_reading`, `_writing` | `landing_http_requests_in_flight` |
| `nginx_connections_waiting` | open connections minus requests in flight |
| logs with `container="nginx"` | `container=~"nginx\|landing"` |

- **ThunderForgeLandingDown**: for 2 minutes, either image reports down, or
  neither reports at all.
- **ThunderForgeLanding5xx**: over 1 % for 10 minutes, on either container.

The new container is named `landing`, and its metrics port `metrics`, as the
pod monitor expects. `scripts/check-observability.mjs` checks each query
against both images' names and both log formats.
