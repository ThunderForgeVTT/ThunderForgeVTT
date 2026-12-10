# Contract: schema-executed mocks for the web host

## `mockServer(page, { role, content })`

Installs, before navigation:

- `page.route("**/graphql")`: parses the request body (`query`,
  `variables`, `operationName`), executes it with graphql-js against
  `apps/thunderforge/schema.graphql` and the fixture root for `content`
  (`ordinary | stress | empty`) and `role`, and fulfils with the result.
  An execution error is a test failure naming the operation and the path,
  never a reply the page sees.
- `page.route("**/authentication/**")`: the session for `role`
  (`signed-out` answers 401), and refusals for login and registration.
- Every other network request is refused and fails the test, as the demo's
  guard does, so no screen can reach a server by accident.

## Fixture roots (`apps/web/e2e-layout/fixtures/`)

One module per content set exporting a root object keyed by `Query` field
(`instanceSettings`, `adminSettings`, `worlds`, …), values as plain objects or
functions of `(args, role)`. Mutations are not served: layout runs never
submit.

## `pnpm layout:fixtures`

Executes every operation the app declares (as collected by
`scripts/check-graphql-contract.mjs`) that a covered web-hosted route uses,
against every content set, and fails on any GraphQL error. Runs first in every
tier and in `scripts/verify.mjs` (FR-003).
