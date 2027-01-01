# Contract: serving

Public port 8080, plain HTTP behind the gateway. GET and HEAD only; anything
else is 405. Accepted differences from nginx are in [research R3 and
R4](../research.md).

| Address | Answer | Caching |
|---|---|---|
| `/` | homepage | `no-cache` |
| `/assets/*`, `/demo/assets/*` | the file, or 404 | 200, 206 and 304: `public, max-age=31536000, immutable`; a 404 is not kept |
| `/demo` | 301 to `/demo/` (relative) | |
| `/demo/`, `/demo/<not a file>` | demo page | `no-cache` |
| `/demo/engine.json` | the file | `no-cache` |
| `/telemetry.json`, `/demo/telemetry.json` | served config, JSON | `no-store` |
| `/gh/*` | [github-window.md](./github-window.md) | |
| `/healthz` | 200, `ok` and a newline, `text/plain` | not logged, never shed |
| any other file | the file | `no-cache` |
| anything else | 404 | |

## Headers

Every homepage and demo answer, errors included:
`X-Content-Type-Options: nosniff` and
`Referrer-Policy: strict-origin-when-cross-origin`.

**Homepage** `Content-Security-Policy`:

```text
default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https://avatars.githubusercontent.com; font-src 'self'; connect-src 'self' <origin>; frame-ancestors 'none'; base-uri 'self'; form-action 'none'
```

**Demo** `Content-Security-Policy`:

```text
connect-src 'self' data: blob: <origin>
```

`<origin>` is the telemetry endpoint's origin, and absent when telemetry is
off or the endpoint cannot be read.

## Compression

- Any file with a `.br` copy is sent as brotli to browsers that accept it,
  typed as the original. The build writes one beside every page, script,
  stylesheet, wasm, SVG, JSON, text file and source map, except the tiny
  `engine.json`. nginx does so only for hashed files, and not source maps.
- Other compressible answers (HTML, CSS, JavaScript, JSON, SVG, wasm) are
  gzipped at level 6 for browsers that accept it.
- Both send `Vary: Accept-Encoding`. An answer compressed on the way out has a
  weak `ETag`.

## Partial and repeated requests

HEAD has GET's headers and no body. A valid range gives 206, an impossible
one 416. `If-None-Match` and `If-Modified-Since` give 304 for a current file.
A path that would leave the folder, encoded or not, is never served.

## Overload and failure

| Case | Answer |
|---|---|
| over 512 requests in flight | 503, `Retry-After: 1` |
| no answer started within 30 seconds | 504 |
| a panic in one request | 500; others are unaffected |

On SIGTERM or SIGINT the server stops accepting, finishes what is running for
up to 25 seconds, and exits 0.
