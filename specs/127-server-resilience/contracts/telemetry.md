# Contract: New server instruments (spec 127, Constitution VII)

Added to `thunderforge_telemetry_policy::INSTRUMENTS` and disclosed in
`docs/guides/telemetry.md`. Counts only; every label value comes from a
fixed list in code. No message, path, id, query text or input is a label.

| Instrument | Unit | Labels |
|------------|------|--------|
| `thunderforge.panics` | `{panic}` | `surface` ∈ `http`, `graphql`, `websocket`, `mcp`, `background`, `blocking`, `other` |
| `thunderforge.refusals` | `{refusal}` | `reason` ∈ the fixed list in contracts/refusals.md |
| `thunderforge.loop.restarts` | `{restart}` | `loop` ∈ `LoopName` (data-model.md) |

New label keys in `SERVER_METRIC_ATTRIBUTES`: `surface`, `loop`
(`reason` already exists).

Panic log events carry the location (file:line) and the panic message
passed through `telemetry::redact` before any export bound for the
project's collector; an operator's own collector may receive the full
message (Constitution VII).
