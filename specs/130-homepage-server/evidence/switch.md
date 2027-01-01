# nginx, our server, and nginx again (T035)

2026-12-31, on one unchanged settings file: telemetry to another collector at
half the sampling, and a stand-in GitHub token. The containers had no way out
to the internet, so `/gh/repo` answers 502 and the token went nowhere.

Each line is an address, its status and the start of its content's SHA-256:

```text
== 1 tf-spec130:nginx
/ 200 7abe50b11643
/demo/ 200 43a3e5b9193d
/telemetry.json 200 d2226a3e6ed1
/demo/telemetry.json 200 d2226a3e6ed1
/healthz 200 dc51b8c96c2d
/gh/repo 502 61b30d408583
{"enabled":true,"endpoint":"https://collector.example.test","sampleRate":0.5,"environment":"production","tier":"operator"}
connect-src 'self' data: blob: https://collector.example.test
token in log or answers: 0
== 2 tf-spec130:homepage
/ 200 7abe50b11643
/demo/ 200 43a3e5b9193d
/telemetry.json 200 79f23b874772
/demo/telemetry.json 200 79f23b874772
/healthz 200 dc51b8c96c2d
/gh/repo 502 df7ff27de919
{"enabled":true,"endpoint":"https://collector.example.test","environment":"production","sampleRate":0.5,"tier":"operator"}
connect-src 'self' data: blob: https://collector.example.test
token in log or answers: 0
== 3 tf-spec130:nginx
/ 200 7abe50b11643
/demo/ 200 43a3e5b9193d
/telemetry.json 200 d2226a3e6ed1
/demo/telemetry.json 200 d2226a3e6ed1
/healthz 200 dc51b8c96c2d
/gh/repo 502 61b30d408583
{"enabled":true,"endpoint":"https://collector.example.test","sampleRate":0.5,"environment":"production","tier":"operator"}
connect-src 'self' data: blob: https://collector.example.test
token in log or answers: 0
```

The pages are identical. `telemetry.json` has the same fields in another
order, and the 502 pages differ in text.

Both checks, each run against nginx, our server and nginx again, passed all
six times: `apps/landing/scripts/check-serving.mjs` and
`scripts/check-homepage-window.mjs`.
