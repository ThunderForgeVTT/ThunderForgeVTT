# Contract (OUT OF SCOPE): the character data source, ADR-125 §6 declaration

Owner decision, 2026-12-18: PDF reader only. Not built unless D&D Beyond
grants permission. Kept as the record of the design, so it could be built
without redesign if that ever changes.

| ADR-125 §6 item | Declaration |
|---|---|
| Connection kind | none of its own: rides on the D&D Beyond username connection; holds no credential |
| Hosts and paths | exactly `https://character-service.dndbeyond.com/character/v5/character/<id>`, id `[0-9]{1,12}`, no query, no userinfo, port 443 |
| Redirects | none followed; any 3xx falls back to the PDF |
| Addresses | resolved first; private, loopback, link-local, unique-local, CGNAT, multicast, documentation and unspecified addresses dropped; pinned to the checked addresses (spec 118 R6's guard, reused) |
| Limits | 10 s connect, 20 s total, 4 MiB body (measured bodies are ~0.55 MiB) |
| Credential | never sent: no `Cookie`, no `Authorization` (FR-072) |
| Feature flag | `feature.dndbeyond_character_data`, off by default, its own admin Features card stating that D&D Beyond's terms govern it |
| Failures | 403, 404, 429, 5xx, timeout, size, redirect, not JSON, `success: false`, unrecognised shape: one fallback to the PDF in the same job, never retried |
| Telemetry | counter `dndbeyond.import.source` with labels `source = data \| pdf` and `skipped = off \| refused \| not_found \| limited \| timeout \| too_large \| redirected \| unrecognised \| server_error`; never an id, username, link or URL |
| Reader | `ddb-json` v1 → the same `ImportedCharacter`; derived values (max HP, AC, save and skill totals) computed or left unread, never guessed |
| Review | says "Read from D&D Beyond's character data" or "Read from the sheet PDF (character data: <reason>)" |
