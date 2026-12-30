# Contract: the GitHub window

| Address | Answer |
|---|---|
| `/gh/repo` | the repository |
| `/gh/contributors` | its contributors |
| `/gh/stargazers?page=N` | one page of stargazers, `N` from 1 to 99 |
| `/gh/stargazers` with any other or no `page` | 400, GitHub is not asked |
| anything else under `/gh/` | 404 |

Extra query parameters are ignored and never passed on.

## Answers

| Case | Status | `X-Cache` |
|---|---|---|
| fetched for this request | 200 | `MISS` |
| fresh | 200 | `HIT` |
| expired, being refreshed | 200 | `UPDATING` |
| expired, last refresh failed | 200 | `STALE` |
| nothing to give, GitHub refused (401, 403, 404, 429) | the same status | `MISS` |
| nothing to give, GitHub failed or could not be reached | 502 | `MISS` |
| nothing to give, GitHub took over 10 seconds | 504 | `MISS` |

While a recent failure is remembered, its status is repeated with `HIT`.

A 200 has GitHub's JSON, `Cache-Control: public, max-age=300` and `nosniff`.
An error has `{"error":"github_unavailable"}`, `Cache-Control: no-store` and
`nosniff`. No other header from GitHub is passed on.

Cache states and times: [data-model.md](../data-model.md#cached-answer).

## What is sent to GitHub

`GET` to one of three fixed addresses, with only these headers of ours:

```text
Accept: application/vnd.github+json
User-Agent: thunderforge.dev
Authorization: Bearer <token>      (only when there is one)
```

Nothing from the visitor is included. Redirects are not followed.

## App sign-in

1. Sign an assertion with the client id, valid from 60 seconds ago.
2. `GET /repos/ThunderForgeVTT/ThunderForgeVTT/installation` for its id.
3. `POST /app/installations/{id}/access_tokens` with:

```json
{"repositories":["ThunderForgeVTT"],"permissions":{"metadata":"read","contents":"write"}}
```

GitHub lists stargazers only to a token with write access, so the token stays
in the server. No assertion, key or token appears in an answer, log line,
metric or error. A test searches all of them.
