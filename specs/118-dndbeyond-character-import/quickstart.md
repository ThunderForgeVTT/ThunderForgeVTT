# Quickstart: proving spec 118

Box rules: heavy runs one at a time under
`FLOOR_MB=4000 <scratchpad>/watchdog.sh <cmd>`, `CARGO_INCREMENTAL=0
CARGO_BUILD_JOBS=6`, `CARGO_TARGET_DIR` unset, and only with 10 GB or more
available. No test reaches dndbeyond.com.

## The master key

Storing a D&D Beyond sign-in needs a master key that is its own secret, not
the instance secret (ADR-125). `mbr-seal` reads it from one of:

- `MASTER_KEY`: 64 hex characters (`openssl rand -hex 32`);
- `MASTER_KEY_FILE`: a path to a file holding the key, mode 0400;
- `MASTER_KEY_BASE64`: the 32 bytes in base64.

`MASTER_KEY_VERSION` (default 1) names the primary version, and
`MASTER_KEY_V<n>` holds a retired key during rotation. Without a key the
server starts, refuses to store a sign-in, and still imports public
characters. On vtt-dev the key goes in the thunderforge SOPS secret in
fluxified; an agent never writes it.

## Server units

```sh
eval "$(node scripts/sqlx-dev-db.mjs)"
make test-rust ARGS="-p thunderforge-server --lib -- dndbeyond secret_sealer user_credentials db_role sheet_import mcp_surface play_pause_surface player_leak"
```

Expected: the link parser and SSRF guard (hostile host, off-host redirect,
private address, oversized and slow bodies, HTML answer), the job's state
moves and claim, the RLS cross-user test, the sealer (round trip, binding
mismatch, rewrap), the redaction tests, and the surface tables all pass.

## Web units

```sh
pnpm -F @thunderforge/web exec vitest run src/pages/user/connections src/pages/world/actor/import src/services/dndBeyondImportJobs
```

## The slice

```sh
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 pnpm e2e:dndbeyond-import
```

Runs `dndbeyond-import-*.spec.ts` against a stand-in D&D Beyond
(`scripts/dndbeyond-stub.mjs`) that serves spec 048's synthetic fixtures at
`/sheet-pdfs/<user>_<id>.pdf`, can refuse without a cookie, and can answer
slowly or with HTML. Expected: the Connections section, a link import seen
through every job state, a placeholder fill, resync, a private sheet with a
session, a failed and a cancelled job, and the assistant tools.

## The pilot (owner, after release)

1. Admin → Features: switch on Character sheet import and D&D Beyond import.
2. Profile → Connections → D&D Beyond: save `mbround18`.
3. The Apprentices → "ex" → Bring a character in → Paste a D&D Beyond link:
   `https://www.dndbeyond.com/characters/987654321`.
4. Watch queued → downloading PDF → parsing → ready for review; choose the
   name, keep the description or clear it; accept; done.
5. "ex" is now "~Nothing~", claimed by Birdie, pictures unchanged, with the
   D&D Beyond link in its settings and Resync offered.
