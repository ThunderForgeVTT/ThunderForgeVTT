# Browser specs on both servers (T017, SC-002)

Measured 2026-12-29. How to run them: [quickstart.md](../quickstart.md).

| Suite | nginx image | Our image |
|-------|-------------|-----------|
| Homepage (`apps/landing/e2e`) | 142 passed, 82 skipped, 0 failed | 142 passed, 82 skipped, 0 failed |
| Demo (`apps/demo/e2e`) | 40 passed, 21 skipped, 8 failed | 40 passed, 21 skipped, 8 failed |

Every spec has the same result on both. The nginx image is from `57c284c5` and
ours from `f1081183`; between them only `apps/landing-server/src` changed, which
the nginx image does not contain. The demo ran as a `VITE_ENGINE_PROBE=1` build
mounted over each image's own.

## What the comparison found

The first run, on our image from `57c284c5`, failed one more demo spec:
`telemetry.spec.ts:149`, 9 of 9 times, against 0 of 9 on nginx. Every small file
took about 41 ms from our server and 0.3 ms from nginx, because the body waited
for the browser to acknowledge the headers. The demo's 333 scripts, styles and
engine files, over six connections, took about 1,400 ms against 25 ms.

`f1081183` turns that wait off (`TCP_NODELAY`). The same load now takes 22 to
27 ms on ours and 21 to 25 ms on nginx, and the spec passes 9 of 9 times.

The delay also exposed a fault in the demo, not in either server: a funnel step
reached before the telemetry chunk arrives is kept without its attributes
(`addPendingStep` in `packages/telemetry/src/session.ts`), so an early click is
counted without its `cta`. It is not fixed here.

## The eight failures both share

They fail the same way on a Vite preview of the same build, so no server causes
them. They are not fixed here.

| Spec | What happens |
|------|--------------|
| `demo-board.spec.ts:196`, `gm-pages.spec.ts:198` | the demo does not answer `actorImages` |
| `demo-pages.spec.ts:38` | the new lore entry is not in the catalogue |
| `fight.spec.ts:116` | the wait for the fight times out |
| `phone-board.spec.ts:66` | buttons in the phone row are covered |
| `rolls-across-tabs.spec.ts:89`, `:173`, `:226` | rolls do not reach the other tab |
