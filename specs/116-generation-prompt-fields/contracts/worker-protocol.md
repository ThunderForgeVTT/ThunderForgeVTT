# Contract: worker protocol (amends spec 112 contracts/worker-protocol.md §1)

**Extended by**: [spec 129](../../129-consistent-pictures/contracts/worker-protocol.md): `references`, reported and routed as `negativePrompt` is.

## POST /api/local-ai/hello

```json
{
  "version": "0.2.0",
  "capabilities": ["image_generation"],
  "modelLabel": "FLUX.1 [schnell] fp8",
  "workflowFingerprint": "sha256:…",
  "capacity": 1,
  "negativePrompt": "ignored"
}
```

- `negativePrompt`: optional, `"honoured"` or `"ignored"`. Omitted when the
  worker does not know. Any other value is stored as unknown, not refused.
- Old workers omit it: unknown. Old servers ignore it.

## POST /api/local-ai/claim

Unchanged shape. `job.negativePrompt` is `""` when the claiming key
reported `ignored`, whatever was asked. A key that does not report
`honoured` is not given a job with "leave out" text while another of the
person's connected keys honours it and has a free slot.

## Worker configuration

| Setting | Default | Meaning |
|---|---|---|
| `IMAGEGEN_NEGATIVE_PROMPT` / `--negative-prompt` | unset | `honoured` or `ignored`; overrides the workflow's statement. Empty = unset. |
| workflow `"_thunderforge".negativePrompt` | — | The statement the shipped workflows carry. |

`thunderforge-local-ai check` prints it: `ok: connected as desktop (FLUX.1
[schnell] fp8; leave out: ignored)`.
