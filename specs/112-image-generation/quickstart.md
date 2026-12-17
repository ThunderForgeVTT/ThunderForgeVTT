# Quickstart: A Game Master Generates an Image

**Feature**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

## Without a GPU (tests, e2e, everyday development)

The `mem` generator returns a fixed PNG and can be told to be slow,
unreachable, busy or failing. The e2e stack sets it from the environment:

```sh
THUNDERFORGE_FEATURE_IMAGE_GENERATION=true
THUNDERFORGE_IMAGEGEN_GENERATOR=mem      # test stacks only; never offered in the UI
```

Proofs, smallest first:

```sh
cargo test -p thunderforge-imagegen                       # workflow placeholders, ComfyUI adapter vs fake server, mem
cargo test -p thunderforge-server image_generation        # admission, limits, rights per target, accept per target, sweep, MCP flow
pnpm e2e:image-generation                                 # the slice (see plan.md, Constitution Check VI)
```

## With ComfyUI on the workstation (owner's 3090 Ti)

1. Install ComfyUI and put the FLUX.1 [schnell] fp8 checkpoint where the
   shipped workflow expects it (the guide names the file).
2. Run it bound to localhost only: `python main.py --listen 127.0.0.1
   --port 8188`. ComfyUI has no authentication and its API can run any
   installed node: never expose it bare.
3. Load `apps/thunderforge/imagegen/flux1-schnell.api.json` in ComfyUI once
   and queue it, to check the model loads.
4. Point a local ThunderForge at it:

   ```sh
   THUNDERFORGE_FEATURE_IMAGE_GENERATION=true
   THUNDERFORGE_IMAGEGEN_GENERATOR=comfyui
   THUNDERFORGE_IMAGEGEN_ENDPOINT=http://127.0.0.1:8188
   ```

5. Open a world as its Game Master, pick an actor's portrait, choose
   **Generate**, describe the picture, and **Use this**.

## vtt-dev (cluster without a GPU)

The cluster reaches the workstation only through an authenticated tunnel.
Options, in the order recommended for a self-hosted setup:

1. **WireGuard / Tailscale** between the workstation and the node, ComfyUI
   behind a small reverse proxy on the workstation that requires the bearer
   token. Endpoint is the workstation's tunnel address.
2. **`cloudflared` / an SSH reverse tunnel** into the cluster network, same
   proxy and token.

Then in fluxified's thunderforge overlay: `THUNDERFORGE_IMAGEGEN_GENERATOR`,
`_ENDPOINT`, `_MODEL_LABEL`, and `THUNDERFORGE_IMAGEGEN_TOKEN` as a SOPS
secret. Leave the flag off in the environment and switch it on from
**Admin → Instance settings → Features**, so it can be turned off without a
deploy when the workstation is busy or off.

## Validation scenarios (map to the spec)

| Scenario | Expect |
|---|---|
| Flag off | No Generate anywhere; `generateImage` → `FEATURE_OFF` (US1-6) |
| Generator stopped | Refusal "not reachable right now" in < 5 s; no job row, no object (US5-2, SC-003) |
| Generate a portrait, accept | Actor's portrait is the picture; `generation` names you, the model label, the seed (US1, US4) |
| Generate, discard / wait 24 h | Actor unchanged; candidate object gone (US1-4) |
| Two requests at once with `max_in_flight = 1` | Second refused `GENERATOR_BUSY` with `retryAfterSeconds`; nothing queued (SC-004) |
| Kill ComfyUI mid-job | Job `FAILED`, nothing stored, not counted (US5-3) |
| Restart the server mid-job | Job `INTERRUPTED` within a minute, not counted |
| Lore cover from the cover slot | Entry's cover is the picture in one accept (US2-1) |
| Scene in play, accept as background | `SCENE_IN_PLAY`, candidate kept (US2-4) |
| Pause the world, generate / accept | `WORLD_PLAY_PAUSED` both (Edge cases) |
| A player | No Generate; direct call `FORBIDDEN`, for each target kind (SC-006) |
| Assistant: five deities | generate → job (wait 25) → accept → `setLoreEntryImagery` for covers; ≤ 4 calls per picture (SC-002) |
| Player views a generated cover | Sees the "Generated" mark, not the prompt (Q3 = A) |
