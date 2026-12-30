# ADR-129: The Local AI Suite Paints From Reference Pictures

**Date:** 2026-12-26
**Status:** Accepted
**Participants:** ThunderForgeVTT Team
**Related:** spec 129 (research R1-R5, R12; contracts/worker-protocol.md), spec 112, spec 116,
ADR-123 (amended here: decision 1's packaged generator and default model)

---

## Problem Statement

A character painted twice comes out as two different people. Spec 129 fixes that by painting
every later picture from an approved reference picture. The suite of ADR-123 cannot: FLUX.1
[schnell] takes no reference pictures, and neither does our ComfyUI adapter.

## Decision

1. **The suite packages `sd-server`** (stable-diffusion.cpp) running **FLUX.2 [klein] 4B** by
   default. Everything else in ADR-123 stands: the worker connects out, the generator is published
   on 127.0.0.1 only, weights are fetched from their publisher and verified by SHA-256, and are
   never committed.
2. **ComfyUI stays as a choice** (`IMAGEGEN_BACKEND=comfyui`, behind a compose profile). It paints
   without references, and says so.
3. **The generator port and its adapters are the shared `mbr-imagegen`**, by git tag. This
   repository keeps the worker protocol, the worker loop and a test painter. Wording comes from
   the shared `mbr-storyboard`. This closes ADR-123's `TODO(shared): mbr-imagegen`.
4. **A worker states whether it can use references** (`supported` or `unsupported`). Silence counts
   as no. A job with references never reaches a worker that has not said yes, and a worker that
   cannot fetch every reference fails the job rather than painting without them.
5. **An existing suite keeps its key and settings.** Updating never deletes a model file; the
   guide says which ones are no longer used.

### What is pinned, and its licence

Checked 2026-12-26. None is gated, and every licence allows commercial use.

| Part | Source and revision | File | Bytes | SHA-256 | Licence |
|------|---------------------|------|-------|---------|---------|
| Transformer | `leejet/FLUX.2-klein-4B-GGUF` at `3b1f5a9dc3abb32238b053aeb3d823c30afdacbd` | `flux-2-klein-4b-Q8_0.gguf` | 4300629440 | `0bba6951258ec8f92d51114a8fa13e66828297bfff58a738f52729b3ef66fa28` | Apache-2.0 |
| Text encoder | `unsloth/Qwen3-4B-GGUF` at `22c9fc8a8c7700b76a1789366280a6a5a1ad1120` | `Qwen3-4B-Q8_0.gguf` | 4280405792 | `eed555233267a33c7e8ee31682762cc7751b3f6d224039086e0e846f05fffa5d` | Apache-2.0 |
| VAE | `black-forest-labs/FLUX.2-klein-4B` at `e7b7dc27f91deacad38e78976d1f2b499d76a294` | `vae/diffusion_pytorch_model.safetensors` | 168120878 | `ca70d2202afe6415bdbcb8793ba8cd99fd159cfe6192381504d6c4d3036e0f04` | Apache-2.0 |
| Server | `ghcr.io/leejet/stable-diffusion.cpp`, revision `c023fcaf56825829abe4a97f1bcb44597c257268` | image | | `1651162bfcaae4d80114145500658ecd073666bb4c0da0f78a80f9261a27e720` (digest) | MIT |

The transformer and text encoder are other publishers' conversions of the original weights
(Black Forest Labs, Qwen); the originals are Apache-2.0 too.

## Consequences

- A person updating the suite downloads about 8.7 GB more, once.
- `sd-server` is run so that model parts not in use wait in main memory (`--offload-to-cpu`). How
  much graphics memory that takes is measured in spec 129's likeness check, not assumed here.
- A negative description is ignored by the default model, as with schnell, and the worker says so
  (spec 116).
- Reference pictures leave the server for the machine that paints: the requester's own, or a
  sharer's after a notice (spec 129, FR-025).

## Rejected Alternatives

- **FLUX.2 [klein] 9B.** The larger model, but its licence is non-commercial.
- **References through a ComfyUI workflow.** It would keep our own adapter beside the shared one.
- **Training a small model per character.** Minutes to hours of GPU time per character, for what
  one reference picture gives.
- **Painting without references when a worker cannot use them.** The person would get a stranger
  and not know why.
