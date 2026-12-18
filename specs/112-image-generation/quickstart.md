# Quickstart: Generating Images on Your Own GPU

**Feature**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md) | **Worker**: [contracts/worker-protocol.md](contracts/worker-protocol.md)

Prerequisite: spec 111 has landed (the worker returns pictures through its
image upload tickets).

## Without a GPU (tests, e2e, everyday development)

The `mem` adapter returns a fixed PNG and can be told to be slow, fail or be
unreachable. Server tests run the worker loop in process; the e2e stack
starts the worker binary with `--generator mem` and a key its fixture
creates.

```sh
cargo test -p thunderforge-imagegen               # placeholders, ComfyUI adapter vs a fake ComfyUI, worker loop vs a fake server
cargo test -p thunderforge-server image_generation
pnpm e2e:image-generation                         # the slice
```

By hand against a local dev server:

```sh
THUNDERFORGE_FEATURE_IMAGE_GENERATION=true        # server
cargo run -p thunderforge-local-ai -- run --generator mem \
  --server http://localhost:42080 --key "$KEY"    # key from Profile → Local AI suite
```

## On the owner's workstation (RTX 3090 Ti, 24 GB) against vtt-dev

1. Prerequisites: NVIDIA driver and the NVIDIA container toolkit (Linux), or
   Docker Desktop with WSL 2 GPU support (Windows); a checkout of the
   repository; ~20 GB free for the model. FLUX.1 [schnell] is gated on
   Hugging Face: accept its terms at
   https://huggingface.co/black-forest-labs/FLUX.1-schnell, then have a read
   token (`HF_TOKEN`) or an `hf auth login`. The box's 31 GB of RAM cannot
   hold the bf16 transformer and T5 at once; the fp8 checkpoint in ComfyUI
   encodes the prompt, frees the text encoders, then loads the transformer
   at 8 bits, so it fits.
2. Fetch the pinned model (prints its licence first, refuses with one line
   if the token is missing or the terms are not accepted, resumes, verifies):

   ```sh
   HF_TOKEN=hf_... scripts/local-ai-fetch-models.sh flux1-schnell-fp8
   ```

3. In vtt-dev (any signed-in account), **Profile → Local AI suite → New key**, name it
   "desktop", copy the key (shown once).
4. Beside `compose.local-ai.yml`, a `.env` (never committed):

   ```sh
   THUNDERFORGE_URL=https://<vtt-dev host>
   THUNDERFORGE_LOCAL_AI_KEY=tfai_…
   ```

5. Start it:

   ```sh
   docker compose -f compose.local-ai.yml up -d --build
   docker compose -f compose.local-ai.yml logs worker   # "connected as desktop (FLUX.1 [schnell] fp8)"
   ```

   It does not restart on its own after a reboot unless `RESTART_POLICY`
   is set in `.env`. ComfyUI's own page is at http://127.0.0.1:8188 for this
   machine only.
6. As administrator, **Admin → Instance settings → Features → Image
   generation**: on. The Local AI suite section shows "desktop: connected".
7. Open a deity's sheet, portrait → **Generate**, describe, **Use this**.

To try Qwen-Image instead: `scripts/local-ai-fetch-models.sh qwen-image-fp8`,
then set `IMAGEGEN_WORKFLOW=workflows/qwen-image-fp8.api.json` and
`IMAGEGEN_MODEL_LABEL="Qwen-Image fp8"` in `.env` and restart the worker.
It is slower and close to the 24 GB limit.

## Validation scenarios

| Scenario | Expect (spec) |
|---|---|
| Flag off | No Generate; `generateImage` → `FEATURE_OFF`; worker routes `503` and the worker idles (US1-6, US6-1) |
| No worker running | No Generate button beside the slot (spec 114 FR-018: shown only once a suite is connected); direct call `NO_GENERATOR_CONNECTED` in < 1 s; nothing stored (FR-009, SC-004) |
| Worker started | Settings shows it connected within 5 s with the model label (US4-2) |
| Generate a portrait, accept | Portrait is the picture; record shows description, model, seed, worker name, requester (US1, US5) |
| Discard / 24 h | Target unchanged, candidate gone (US1-4) |
| Cancel while generating | Worker stops within 5 s; ComfyUI's other queued work untouched; nothing stored (US1-5) |
| Second request while one runs | `ALREADY_GENERATING` / `GENERATOR_BUSY` with `retryAfterSeconds`; nothing queued (FR-012) |
| Stop the worker mid-job | Job `INTERRUPTED` within ~30 s, not counted; late upload `410` (Edge cases) |
| Unload the model / force an OOM | Job `FAILED` (`out_of_memory`), not counted (Edge cases) |
| Revoke the key | Worker stops with "key revoked"; its running job interrupted (US4-3) |
| Corrupt a model file, re-run fetch | Mismatch reported, file re-fetched, script exits non-zero until it verifies (US4-5) |
| Lore cover from the cover slot | Cover set in one accept (US2-1) |
| Scene in play | Accept as background → `SCENE_IN_PLAY`, candidate kept (US2-4) |
| Paused world | Generate and accept → `WORLD_PLAY_PAUSED` |
| A player with their own worker, world allows player art | Generates and accepts their character's portrait (US1-7) |
| A player: a lore entry they can't edit, or player art withheld | No Generate there; direct call `FORBIDDEN` (US1-8, SC-006) |
| A player whose own worker is off while the GM's runs | `NO_GENERATOR_CONNECTED`: never routed to the GM's worker |
| A worker key on any GraphQL route | Refused everywhere but the worker routes (FR-017, SC-006) |
| Player views a generated cover | "Generated" mark, no description (US5-2) |
| Assistant, five deities | generate → job (wait 25) → accept → `setLoreEntryImagery` for covers; ≤ 4 calls per picture (SC-003) |
