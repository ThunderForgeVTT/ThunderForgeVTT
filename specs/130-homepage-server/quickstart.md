# Quickstart: proving the homepage server

Commands run from the repository root. Those marked *new* are created by this
feature. Heavy ones run under the shared lock:
`flock ~/.cache/thunderforge/heavy.lock <command>`.

**Needs**: Rust stable, Node and pnpm, Docker, and a built site
(`pnpm -F @thunderforge/demo run build`, then the landing's `e2e` or `build`).
No GitHub credentials: every check uses a stand-in.

> nginx was removed on 2027-01-01 (T040), and with it `make landing-image`,
> `check-homepage-load.mjs` and the nginx runs below. Step 4's results are in
> [evidence/load.md](./evidence/load.md). `pnpm e2e:homepage-server` runs what
> is left of steps 2 and 3.

## 1. The rules, without a container

```bash
cargo test -p thunderforge-site -p thunderforge-landing-server   # new
make test-rust ARGS="-p thunderforge-server --lib static_files"
```

Expected: all pass. They cover each cache state, a thousand requests at once
causing one to GitHub, a simulated 24-hour outage, token signing, renewal,
refusal and retry, telemetry off, default, redirected and invalid, and a
search of all output for the token.

The second command shows the game server still serves the demo by the shared
rules.

## 2. Both images, the same checks

```bash
make landing-image                                                # nginx
make homepage-image                                               # new
node apps/landing/scripts/check-serving.mjs --image <nginx tag>   # flag is new
node apps/landing/scripts/check-serving.mjs --image <new tag>
node scripts/check-homepage-window.mjs --image <each tag>         # new
```

Expected: both pass. The output lists each accepted difference by its row in
[research R3 and R4](./research.md), and no other.

## 3. The slice

```bash
pnpm e2e:homepage-server        # new: checks on the new image
pnpm e2e:landing                # neighbour
pnpm e2e:telemetry              # neighbour
```

The browser specs of both pages also run against each image, on one commit
(SC-002). Start the image with `-e TELEMETRY=false`, as the preview is, then:

```bash
cd apps/landing && THUNDERFORGE_LANDING_E2E_URL=http://127.0.0.1:<port> pnpm exec playwright test
cd apps/demo && THUNDERFORGE_DEMO_E2E_URL=http://127.0.0.1:<port> pnpm exec playwright test
```

The demo's specs read the engine through a probe that only a
`VITE_ENGINE_PROBE=1` build has, so for them mount such a build of `data/demo`
over the image's own. The results are in
[evidence/browser-specs.md](./evidence/browser-specs.md).

## 4. Speed, memory and size

Run the same load on both images on one quiet machine: the homepage, a hashed
script with and without brotli, the engine, and `/gh/repo`.

```bash
taskset -c 8-15 node scripts/check-homepage-load.mjs \
  --nginx <nginx tag> --image <our tag>
```

Expected, for the new image:

- p50 and p95 no higher than nginx, beyond the spread between repeat runs;
- at most 64 MB of memory;
- a size no larger than the nginx image of the same commit.

## 5. Monitoring

```bash
make observability-check
```

Then rehearse, on a test environment, for each image: stop it (down alert
after 2 minutes), and make over 1 % of requests fail (5xx alert after 10).
Every Landing panel has data for both.

## 6. The switch and back

Needs the owner's go-ahead.

1. Run `make observability`, so the alerts and the dashboard read both images.
   Then deploy the new image. Open `/` and `/demo/`, and check the star chart.
2. Check the dashboard, and search the log for addresses, user agents, query
   strings and the token. Repeat the search after a day.
3. Going back is reverting that deploy: same settings, same secrets.

nginx is removed only when the owner accepts the new image.
