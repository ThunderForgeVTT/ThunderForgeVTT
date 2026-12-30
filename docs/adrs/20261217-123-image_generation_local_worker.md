# ADR-123: Image Generation Runs on the Person's Own GPU Through an Outbound Worker

**Date:** 2026-12-17
**Status:** Accepted; the packaged generator and default model are amended by [ADR-129](./20261226-129-reference_picture_generator.md)
**Participants:** ThunderForgeVTT Team
**Related:** spec 112 (research R1-R4, R13, R14; contracts/worker-protocol.md), spec 111 (image upload tickets), constitution 1.7.0 (Principle VII's scope)

---

## Problem Statement

Game Masters want pictures for their characters, lore, worlds and scenes, and their
assistants want to make them too (the five deities). The instance's cluster has no GPU. The
owner's workstation has a 24 GB card behind a home connection. The owner does not want anyone's
descriptions to reach anyone else's machine, and does not want a generator dependency in the
server: an instance where nobody runs a generator must be exactly today's instance.

## Decision

1. **ThunderForge's local AI suite.** A person who wants to generate runs, on their own machine,
   a packaged ComfyUI (pinned release, pinned FLUX.1 [schnell] fp8 by default, weights fetched
   from the publisher and verified by SHA-256, never committed) and a worker program from this
   repository (`apps/thunderforge-local-ai`). The worker connects **out** to the server over
   HTTPS. No tunnel, no open port, no certificate on the person's machine; ComfyUI is published
   on 127.0.0.1 only.
2. **Worker keys, not assistant connections.** The person makes a key under Profile → Local AI
   suite: 32 random bytes shown once as `tfai_<base64url>`, stored as SHA-256, at most five
   unrevoked per person. A key authorizes only the worker routes under `/api/local-ai/` and only
   for jobs its owner requested. It is not a GraphQL credential and never reaches the MCP
   surface.
3. **No shared worker.** A request reaches only the requester's own worker. A request made while
   none of theirs is connected is refused at once (`NO_GENERATOR_CONNECTED`), never queued for
   someone else's GPU.
4. **Long-poll protocol over plain routes.** `hello`, `claim` (25 s long-poll, woken in process,
   or by a once-a-second look across replicas), `progress` beats every 3 s that carry
   cancellation back, and `fail` with a bounded code. Pictures come back through a spec 111
   upload ticket of a new `generation` kind, validated with the target's own rules.
5. **Candidate, then accept.** A finished picture is a candidate, the requester's alone, for 24
   hours. Accepting runs the target's own upload implementation as the accepter, so their rights,
   the pause and the size limits are checked again. Nothing changes on the target until then.
6. **The worker sends no telemetry of its own.** It logs to stdout. Its outcomes and bounded
   failure codes reach the server through the worker routes, where the server's own instruments
   count them. Constitution 1.7.0 scopes Principle VII to what the project or an operator runs;
   a program a person runs on their own machine, that sends nothing of its own and whose outcomes
   the server already counts, complies.

## Consequences

- The server gains two tables (`local_ai_keys`, `image_generation_jobs`), four routes, a sweep,
  and a flag (`feature.image_generation`, off by default). With the flag off, generate and key
  creation are refused and the worker routes answer 503; accepting a candidate made before still
  works for its 24 hours.
- Each person's GPU carries only their own load; the server never holds a generator address or
  credential.
- The generic half of `crates/thunderforge-imagegen` (port, ComfyUI and in-memory adapters, the
  workflow loader) is proposed upstream as `mbr-imagegen` and kept here meanwhile behind
  `// TODO(shared): mbr-imagegen`.

## Rejected Alternatives

- **The server calls ComfyUI through a tunnel.** An inbound path to a desktop that must stay up
  and be authenticated by a proxy, re-plumbed per person; and ComfyUI's API runs any installed
  node, so exposing it is a liability.
- **Generation in the cluster.** No GPU there.
- **An OAuth connection with a worker scope.** Built for an assistant calling tools; a worker
  permission would sit on the assistant consent page.
- **A GraphQL subscription or GraphQL with a worker identity.** Every resolver's context would
  learn a third kind of caller, and the generated MCP surface would have to exclude it forever.
- **NATS/JetStream.** A new dependency for one queue of length about one.
- **Full Principle VII telemetry in the worker.** A desktop program phoning home on its own is
  hard to justify, and the server already has every outcome.
