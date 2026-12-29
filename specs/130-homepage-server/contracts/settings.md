# Contract: settings

Names in the first table exist today and keep their meaning, so either image
runs with the same settings and secrets (SC-010).

| Variable | Default | Meaning |
|---|---|---|
| `TELEMETRY` | `true` | `false`, `0`, `no` or `off`, in any case, turns it off |
| `THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT` | the project's endpoint | where browsers send telemetry |
| `THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE` | `1.0` | 0 to 1 |
| `LANDING_GITHUB_APP_CLIENT_ID` | none | with the key: sign in as the App |
| `LANDING_GITHUB_APP_PRIVATE_KEY_BASE64` | none | the App's PEM key, base64 |
| `GITHUB_TOKEN` | none | used when the App is not set |

New, each also a command-line flag. The image sets what it needs, so a
deployment sets none of them.

| Variable | Default | Meaning |
|---|---|---|
| `STATIC_DIR` | `/srv/site` | folder with the built site |
| `LANDING_LISTEN` | `0.0.0.0:8080` | public address |
| `LANDING_METRICS_LISTEN` | `0.0.0.0:9113` | private address for metrics |
| `LANDING_GITHUB_API` | `https://api.github.com` | for tests: `https`, or `http` on loopback |
| `THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT` | `production` | the environment browsers report; the game server already reads this name, with its own default `self-hosted` |
| `RUST_LOG` | `info` | the server's own messages |

An empty value counts as unset.

## Invalid values

| Problem | What happens |
|---|---|
| telemetry endpoint is not a URL | starts; warns; tier Anonymous; no outside origin allowed |
| telemetry endpoint is a URL browsers cannot send to (`ftp://…`) | starts; warns; the tier the shared rule gives; no outside origin allowed |
| sample rate is not a number, or is out of range | starts; warns; 1.0, or the nearest limit |
| App key is not valid | starts; logs that, without the key; retries |
| only one of the two App settings | starts; warns; uses `GITHUB_TOKEN` or nothing |
| `STATIC_DIR` has no homepage | does not start |
| a listen address or `LANDING_GITHUB_API` is not valid | does not start |

Secrets are read from the environment only, so they never show in a process
list.
