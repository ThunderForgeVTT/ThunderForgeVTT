# UI Contract: Connections Page

What bookmarks, guides, server messages and tests may rely on.

## Addresses

| Address | Behaviour |
| --- | --- |
| `/settings/connections` | The Connections page. Requires sign-in. |
| `/settings/connections#assistants` | The page with the Assistants section scrolled into view and its heading focused. |
| `/settings/connections#local-ai` | The same for Local AI suites. |
| `/settings/assistants` | Replaced in history by `/settings/connections#assistants`. |
| `/settings/local-ai` | Replaced in history by `/settings/connections#local-ai`. |

A signed-out visitor to any of them signs in and then lands on the
Connections page at that section.

## Header menu

The signed-in menu, in order:

1. Open welcome hall (or Open admin command center)
2. World archive
3. **Connections** (new; connections icon, a cable with two plugs)
4. Your account
5. the demo, where offered
6. Sign out

The demo build shows neither Connections nor Sign out.

## Test ids

The page:

| Test id | What |
| --- | --- |
| `connections-page` | the page's `<main>` |
| `connections-nav` | the in-page list of section links |
| `connections-section-assistants` | the Assistants `<section>` |
| `connections-section-local-ai` | the Local AI suites `<section>` |
| `connections-none-offered` | shown when no kind is offered |
| `connections-kind-off` | the "switched off on this instance" note for a deep link to a hidden kind |
| `welcome-connections` | the welcome page's Connections link |

The section ids are kept from the pages they replace:

- `assistant-connection`, `assistant-revoke`, `assistants-none`;
- `local-ai-key`, `local-ai-key-create`, `local-ai-key-name`,
  `local-ai-key-revoke`, `local-ai-key-secret`, `local-ai-key-secret-value`,
  `local-ai-key-state`, `local-ai-none`.

`local-ai-off` is retired. A switched-off kind has no section, and a deep
link to it shows `connections-kind-off`.

`welcome-local-ai` is retired, replaced by `welcome-connections`.

## Words

| Where | Words |
| --- | --- |
| Menu entry | "Connections", directly above "Your account", with the `connections` icon |
| Page heading | "Connections" |
| Page lead | "Everything outside ThunderForge that you have connected to your account. Disconnecting one stops it at once." |
| Assistants description | "AI assistants you have connected act for you: they reach only the worlds you chose, and only what you may see there. One unused for 90 days is disconnected by itself." |
| Local AI suites description | "Image generators on your own computer, for pictures of your characters, lore and scenes." |
| None offered | "This instance offers no outside connections at the moment." |
| Kind switched off | "{Title} is switched off on this instance." |
| Server, no generator connected | "No image generator is connected to your profile. Run ThunderForge's local AI suite and connect it under Profile → Connections." |
| Generate button | none: shown only when a suite is connected (FR-018), so there is no connect hint beside a slot |
