# Contract: worker protocol (amends spec 112 and 116)

**Hello** gains `"references": "supported" | "unsupported"`, optional. An
unknown value reads as absent. An old server ignores it.

**Claim** gains `"references": [{"position": 1, "path":
"/api/local-ai/jobs/{id}/references/1"}, …]`, absent when there are none, in
order. `prompt` is then the painted wording, which says "image 1" and so on.

- A job with references is offered only to a key that reported `supported`.
- Rights are checked again at claim. If one is lost, or a reference is gone,
  the job fails with `reference_unavailable` and the worker is offered the
  next job. It never sees the failed one.

**`GET /api/local-ai/jobs/{id}/references/{n}`**, with the worker's key:

- `200 image/png`, longest side at most 1344, `Cache-Control: no-store`;
- `404` with the same body for an unknown job, another key's job, a job not
  running, an unknown position, and a reference that was removed or taken
  down.

A worker that cannot fetch every reference fails the job with
`reference_unavailable`. It never paints without them (SC-005).

`FAIL_CODES` gains `reference_unavailable`.
