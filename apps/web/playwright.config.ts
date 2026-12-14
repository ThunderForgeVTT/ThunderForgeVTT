import { defineConfig, devices } from "@playwright/test";

// One place, so the server Playwright probes is always the server it talks to.
//
// These were two literals naming port 5173 independently. Under
// `scripts/e2e-parallel.mjs` each shard runs against its own stack on its own
// port, and a hardcoded probe URL means every shard checks 5173 — reusing a
// stack it is not testing, or starting one that collides with the others.
const baseURL = process.env.PLAYWRIGHT_BASE_URL ?? "http://localhost:5173";

// `e2e-parallel.mjs` builds, migrates, seeds and starts every stack itself,
// then waits for each to answer before a shard runs. Playwright must not also
// try: `reuseExistingServer` would have it adopt whatever is on that port, and
// on a free port it would start a `pnpm run dev` bound to the config's own
// defaults rather than to this shard's database and bucket.
const stackIsExternal = process.env.THUNDERFORGE_E2E_EXTERNAL_STACK === "1";

/** `e2e/journeys/**`: see the projects below, and `scripts/journeys.mjs`. */
const JOURNEYS = /[\\/]e2e[\\/]journeys[\\/]/;

/**
 * The specs that need an instance nobody has set up yet.
 *
 * One pattern, used by both projects, so the partition cannot drift: whatever
 * `first-run` matches is exactly what `chromium` refuses. Keep it in step with
 * `isFirstRunSpec` in `scripts/e2e/specs.mjs`, which decides which *stack* a
 * file is routed to.
 */
const FIRST_RUN = /instance-(setup|first-run-[a-z]+)\.spec\.ts$/;

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: true,
  reporter: [["html", { open: "never" }]],
  globalSetup: "./e2e/fixtures/global-setup.ts",
  use: {
    baseURL,
    // An action that waits forever reports the wrong thing, slowly.
    //
    // Playwright's default action timeout is off, so a locator action waiting
    // on an element that never appears is bounded only by the *test* budget.
    // It then fails against whatever call happened to be pending at that
    // moment, which is usually cleanup. Two failures cost a day between them
    // for exactly this reason: a player join clicked "Enter world" on a page
    // that renders no such link and burned its full 480 seconds before
    // reporting `playerContext.close()` in a `finally` block; and an engine
    // loader read an attribute off a locator that had legitimately detached,
    // turning "the engine loaded quickly" into a 30-second timeout blamed on
    // the progress bar.
    //
    // 30 seconds is deliberately generous — every wait a test genuinely
    // depends on is already written with its own explicit, larger timeout, so
    // this only bounds the ones nobody chose. It converts that whole class
    // from "a full budget, wrong location" into "half a minute, right line".
    actionTimeout: 30_000,
    trace: "on-first-retry",
    screenshot: "only-on-failure",
    launchOptions: {
      // Without these the browser gets no GPU and Bevy falls back to
      // SwiftShader — the engine then runs at roughly 4fps, and tests that
      // reload the ~190MB WASM bundle several times (or open a second
      // browser context) exhaust their timeout before they can fail or
      // pass on their own merits. Measured in the engine sandbox: 240ms a
      // frame software, 16.6ms with these flags.
      args: [
        "--enable-gpu",
        "--enable-gpu-rasterization",
        // ANGLE over Vulkan is the combination that works headless on Linux.
        "--use-gl=angle",
        "--use-angle=vulkan",
        // VMs and older drivers are blocklisted by default; without this
        // the flags above are accepted and then quietly ignored.
        "--ignore-gpu-blocklist",
        // Spec 037 FR-008: `getDisplayMedia`'s picker is browser chrome, not
        // page content, so Playwright cannot answer it. These auto-approve
        // capture and choose a source.
        //
        // What that proves: the capture path produces an image, the image
        // reaches the review, removing it removes it from what is sent, and
        // declining still submits. What it does **not** prove is that a person
        // saw a picker — the flag is what removed it. The picker itself stays
        // on the by-hand pass in `quickstart.md`, named there rather than
        // quietly assumed covered here.
        "--use-fake-ui-for-media-stream",
        "--auto-select-desktop-capture-source=Entire screen",
      ],
    },
  },
  // Two projects, and they are a partition of the suite by *stack* rather than
  // by browser.
  //
  // Spec 040 US1 is first-run setup, and it cannot be observed against the
  // stack every other spec uses: that one is cloned from a seeded template
  // where the platform administrator already exists and setup is already
  // complete, so `/setup` redirects and the story is unreachable. That is the
  // whole reason no setup spec existed before — not that nobody wrote one, but
  // that there was nowhere to run it.
  //
  // `chromium` ignores the first-run specs and `first-run` matches only
  // them, so neither lane can pick up the other's files even when
  // `e2e-parallel.mjs` names them positionally. Both use the same browser;
  // what differs is the database behind `PLAYWRIGHT_BASE_URL`.
  //
  // There are three of them since spec 064 — the original walk, a private
  // instance and a public one — and each needs a *pristine* instance, because
  // setup completes once and cannot be re-walked. `e2e-parallel.mjs` gives
  // the lane a stack per spec for that reason.
  projects: [
    //
    // Journeys (`e2e/journeys`) are in neither. They run on a throwaway
    // instance of their own through `pnpm journeys` and
    // `playwright.journeys.config.ts`, and a `.journey.spec.ts` would
    // otherwise match the default `.spec.ts` pattern and run here, against a
    // shard's database. Ignored per project, because a project's `testIgnore`
    // replaces the top-level one rather than adding to it.
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
      testIgnore: [FIRST_RUN, JOURNEYS],
    },
    {
      name: "first-run",
      use: { ...devices["Desktop Chrome"] },
      testMatch: FIRST_RUN,
      testIgnore: JOURNEYS,
    },
  ],
  webServer: stackIsExternal
    ? undefined
    : {
        command: "pnpm run dev",
        url: baseURL,
        reuseExistingServer: true,
        timeout: 120_000,
        env: {
          // Every auth route is rate limited per IP per path: 15/min for
          // login and register, 40/min for the rest — including
          // `/authentication/setup/status`, which `App.tsx` calls on *every*
          // page load and which gates the whole router. A suite that
          // registers a throwaway user per test blows through both budgets,
          // and the symptom is not a 429 anywhere in the test output: it is a
          // form that never renders, because the app replaced itself with
          // "ThunderForge could not load the current instance state".
          //
          // The server already provides exactly this escape hatch for exactly
          // this reason (`auth_middleware.rs` — debug builds only, compiled
          // out of a release binary, announced loudly in the log), and
          // `scripts/torture.mjs` already sets it. The e2e harness is the same
          // kind of harness and needs it for the same reason.
          //
          // Note this only reaches a dev stack Playwright itself starts:
          // `reuseExistingServer` means an already-running stack keeps
          // whatever environment it was launched with.
          THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT: "1",
          // Spec 107: the debug-only route that mints an assistant connection
          // for the signed-in person (`fixtures/assistants.ts`). A release build
          // has no such route whatever this says.
          THUNDERFORGE_E2E_MINT_ASSISTANT: "1",
          // Spec 086 (FR-036): a test stack never exports telemetry.
          TELEMETRY: "false",
        },
      },
});
