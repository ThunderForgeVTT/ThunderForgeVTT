# Contract: Admin sections, addresses and redirects (spec 115)

## Sections, in nav order

| id | Address | Label | Owned by card |
|---|---|---|---|
| overview | `/admin` | Overview | — |
| features | `/admin/features` | Features | — |
| identity | `/admin/identity` | Instance identity | — |
| sign-in | `/admin/sign-in` | Sign-in & access | — |
| mail | `/admin/mail` | Mail | mail |
| storage | `/admin/storage` | File storage | — |
| image-generation | `/admin/image-generation` | Image generation | image-generation |
| assistants | `/admin/assistants` | AI assistants | ai-assistants |
| legal | `/admin/legal` | Legal & notices | — |
| moderation | `/admin/moderation` | Moderation | — |
| play-pauses | `/admin/play-pauses` | Play pauses | — |
| integrations | `/admin/integrations` | Integrations | — |
| telemetry | `/admin/telemetry` | Telemetry | — |
| all-settings | `/admin/all-settings` | All settings | — |
| other | `/admin/other` | Other settings | — (shown only when non-empty) |

Telemetry is not owned by its card: Constitution VII requires the
disclosure in the admin settings whether telemetry is on or off.

## Old addresses

| Old | Lands on |
|---|---|
| `/admin/configuration` | `/admin/sign-in` (`#github-applications` → `/admin/integrations`) |
| `/admin/instance` | `/admin/all-settings` |
| `/admin/instance?group=<slug>` | the group's home section, scrolled to the group |
| `/admin/readiness` | `/admin` (Attention lists every readiness gap) |
| `/admin/security`, `/admin/system` | `/admin/sign-in` |
| `/admin/access` | `/admin/sign-in` |
| `/admin/oauth` | `/admin/sign-in` |
| `/admin/analytics`, `/admin/welcome`, `/admin/settings` | `/admin` |
| `/admin/mail`, `/admin/storage`, `/admin/legal`, `/admin/moderation`, `/admin/play-pauses` | unchanged |

## Hiding

While a card is off, each section it owns is absent from the nav and the
stream. Its address replaces itself with `/admin/features?off=<cardId>`,
which scrolls to that card and shows "This feature is off." Switching it on
adds the sections back without a reload (the stream re-reads
`adminFeatures` after any switch or Apply).

## Route registries

Every literal path added to `AppRoutes.tsx` is added to
`apps/web/src/telemetry/routes.ts` (`ROUTE_TEMPLATES`) and to
`apps/web/e2e-layout/routes.ts` (redirects as `excluded` with reason).
