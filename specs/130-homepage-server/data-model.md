# Data model: the homepage on our own server

Everything here is in memory. Nothing is stored between restarts.

## GitHub key

| Value | Asked as | Sent to GitHub |
|---|---|---|
| Repository | `/gh/repo` | `/repos/ThunderForgeVTT/ThunderForgeVTT` |
| Contributors | `/gh/contributors` | `…/contributors?per_page=100` |
| Stargazers(page) | `/gh/stargazers?page=N` | `…/stargazers?per_page=100&page=N` |

`page` is 1 to 99, without a leading zero. A page outside that cannot be
constructed, so it cannot reach GitHub.

## Cached answer

| Field | Meaning |
|---|---|
| `body` | JSON from GitHub, at most 2 MiB |
| `content_type` | as GitHub sent it |
| `fetched_at` | when the good answer arrived |

Each key also has `retry_after` (no request before this time) and
`refreshing` (whether one is running). All bodies together stay under 20 MB;
the oldest `fetched_at` is dropped first.

### States

| State | Condition | Visitor gets | GitHub asked |
|---|---|---|---|
| Empty | no good answer, no recent failure | waits for the one request | yes, once |
| Failed | no good answer, failure under 1 minute ago | the error, at once | no |
| Fresh | good answer under 10 minutes old | it | no |
| Expired | 10 minutes to 7 days old | it, at once | once, in the background |
| Expired, waiting | the same, last refresh failed under 1 minute ago | it, at once | no |
| Too old | over 7 days | treated as Empty or Failed | as there |

### Transitions

- Good answer (200): becomes Fresh and clears `retry_after`.
- Anything else, including a timeout, an oversized body or a panic: keeps the
  last good answer and sets `retry_after` to one minute from now.
- `refreshing` is cleared however the request ends.
- A visitor who leaves does not cancel the request that others wait for.

## GitHub credential

| Kind | Chosen when | Renewed |
|---|---|---|
| App | client id and key are both set | yes |
| Token | otherwise, `GITHUB_TOKEN` is set | no |
| None | otherwise | no |

An App credential holds the token and its expiry. Its states:

- **None yet**: requests go out without one; retry every 60 seconds.
- **Valid**: used; renewed 5 minutes before it expires.
- **Renewal failing**: the old token is used until it expires, then none;
  retry every 60 seconds.

The key and the token have types that print as redacted.

## Telemetry settings

| Field | Rule |
|---|---|
| `enabled` | off for `false`, `0`, `no` or `off` in any case; otherwise on |
| `endpoint` | the project's default when unset or empty |
| `sample_rate` | 0 to 1; 1.0 when unset or not a number |
| `environment` | `production` here |
| `instance_id` | absent here |
| `tier` | from `thunderforge-telemetry-policy`; an unreadable endpoint is Anonymous |

The served config and the pages' `connect-src` both come from this one value.
When telemetry is off, or the endpoint cannot be read, no outside origin is
allowed.

## Request record

`time`, `method`, `path`, `status`, `bytes`, `request_time`, `cache`,
`referrer_origin`. Defined in
[contracts/log-and-metrics.md](./contracts/log-and-metrics.md).

## Site files

A folder given at start: the homepage's `index.html` and `assets/`, and
`demo/` with its own. If the homepage's `index.html` is missing, the server
refuses to start. If the demo's is missing, it logs a warning and `/demo/`
answers 404.
