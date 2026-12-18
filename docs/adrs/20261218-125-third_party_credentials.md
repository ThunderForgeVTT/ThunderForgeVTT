# ADR-125: Third-Party Connections and the Credentials Users Bring

**Date:** 2026-12-18
**Status:** Accepted (owner, 2026-12-18)
**Participants:** ThunderForgeVTT Team
**Related:** mbround18-shared spec 021 (`mbr-seal`, `mbr-store-postgres`), spec 118 (D&D Beyond character import), spec 114 (Connections page), spec 107
(FR-029, connections are never an assistant's), spec 034 (repository credentials), spec 112 and
ADR-123 (worker keys), constitution Principle VII (telemetry), `crates/thunderforge-server/src/crypto.rs`

---

## Problem Statement

ThunderForge is starting to act on people's behalf at other services: a person's D&D Beyond
character sheet, fetched by the server with a credential the person brings (spec 118). This is the
bring-your-own-key model. The person holds an account somewhere else and lends ThunderForge just
enough of it to do one job. More integrations will follow the same shape, so the rules belong in
one place before the first one ships.

What the server stores today, and how:

| What | Example | How it is kept |
|---|---|---|
| Tokens we issue and only verify | assistant connections, upload tickets, image-worker keys, picture links | a hash (`token_hash BYTEA`); the plain token is shown once and never stored |
| Secrets we must read back | two-factor secrets, OAuth access and refresh tokens, mail outbox bodies, secret instance settings | `crypto.rs` format `v1`: AES-256-GCM under **one key per instance**, derived from the instance secret by SHA-256, as `v1.<nonce>.<ciphertext>` |

`v1` is sound for what it was built for, but a credential a user brings needs more than it gives:

- **No binding to the owner.** The same key encrypts everything, so a ciphertext copied from one
  user's row into another's still decrypts.
- **No rotation path.** Rotating the instance secret makes every stored value unreadable, which
  `crypto.rs` documents. Nothing can be re-wrapped.
- **No database-level isolation.** Every row is reachable by any query the server runs. One wrong
  `WHERE` clause can hand one person's credential to another.
- **Who connects matters.** On vtt-dev the server connects as `thunderforge`: not a superuser, no
  `BYPASSRLS`, but **owner of every table**. The Docker Compose files (`compose.yml`,
  `compose.dev.yml`, `compose.e2e.yml`, `compose.journeys.yml`), the e2e stacks and `.env.example`
  connect as `postgres`, a **superuser**, and a superuser skips row-level security entirely.

## Decision

### 1. Two kinds of secret, two treatments

- **Tokens we issue are hashed, never encrypted.** This is unchanged: if the server never needs the
  plain value again, it must not be able to recover it.
- **Credentials we must use are encrypted with envelope encryption, in the application.** Postgres
  never sees a plaintext or a key: no `pgcrypto`, because its arguments reach query logs and
  `pg_stat_statements`.

### 2. Envelope encryption with the shared `mbr-seal` crate

- **Use `mbr-seal` (mbround18-shared), not a second implementation.** It already does envelope
  encryption: a random 256-bit data key (DEK) per value, XChaCha20-Poly1305, the DEK wrapped by a
  versioned key-encryption key (KEK), and a self-describing `MS1` format. An unknown version is
  refused, keys are zeroed, and known-answer vectors are pinned. Shared spec 021 adds
  `Sealer::seal_secret` and `open_secret` over a `SecretString`, `masked_hint`, and an RLS helper in
  `mbr-store-postgres`. It is depended on by git tag, never by path or branch.
- **The KEK is its own secret, not the instance secret.** `mbr-seal` loads it from `MASTER_KEY`,
  `MASTER_KEY_FILE` or `MASTER_KEY_BASE64`, filled from a SOPS-encrypted env file like the other
  secrets. Keeping it apart from the instance secret means either can rotate without the other. A
  KMS or Vault can supply it later through a port.
- **The binding ties each value to its place.** Every value is sealed with a `RecordBinding` of
  table (`user_credentials`), credential kind, owning user (the tenant) and schema version. A blob
  moved to another user's row, or to another kind, fails as `Tampered`.
- **Rotation re-wraps.** A new KEK version means `rewrap`. Only the DEKs change, and the sealed
  credentials are untouched.
- **`v1` stays exactly as it is.** The existing `crypto.rs` values (two-factor secrets, OAuth
  tokens, mail bodies, secret settings) stay readable and are written as before. Moving them to
  `mbr-seal` is a separate, deliberate migration with its own spec, never a side effect.
- **Until the tag exists.** Shared spec 021 is on branch `021-user-secrets` and is not yet tagged.
  Code that needs it before then sits behind a small `SecretSealer` port, marked
  `// TODO(shared): envelope-secrets`, and its storage ships behind a feature flag that is off by
  default. When the tag lands, the adapter swaps. Anything sealed by the stopgap on a test instance
  is re-entered by its owner, never converted silently.

### 3. User credentials live in their own table, under row-level security

- **One table** holds the credentials users bring (`user_credentials`: owner, kind, the sealed value,
  a masked hint, timestamps). It is not a column scattered across feature tables, so every
  credential gets one set of rules.
- **Row-level security, forced.** The table has `ENABLE ROW LEVEL SECURITY` and
  `FORCE ROW LEVEL SECURITY`. `FORCE` is needed because the server's role owns its tables. One
  policy, for every command, admits only rows where
  `user_id = current_setting('app.current_user_id', true)::uuid`.
- **The owner is set per transaction.** Every read or write runs in a transaction that first calls
  `set_config('app.current_user_id', <id>, true)`. The `true` makes it local, so a pooled
  connection never carries one person's identity into the next request.
- **Jobs act as their owner.** A background job that uses a credential (spec 118's download) sets
  the job's owner the same way. No code path reads another user's credential "as the system".
- **Deleting is part of the design.** Removing a connection deletes its credential. Deleting an
  account deletes all of them, in the same transaction as the account, by cascade. A data export
  says which credentials exist and when they were saved, never their values.

### 4. The database role must not bypass row-level security

- The server connects as a role that is **neither a superuser nor `BYPASSRLS`**, in every
  environment. vtt-dev already does (`thunderforge`).
- Compose, the dev stack and the e2e stacks move to the same shape:
  - a non-superuser application role owns the schema and runs migrations;
  - `postgres` stays only for creating databases and roles.

  A spec of its own makes this change. The owner split it out of spec 118 on 2026-12-18, because
  it touches every stack and the e2e harness and nothing in 118 depends on it. Spec 118 ships
  the start-up warning below and the cross-user test under a non-superuser role; vtt-dev
  already connects as one. Self-hosters get the change through the compose file and a release
  note.
- **A start-up check:** the server logs a warning when its role is a superuser or has `BYPASSRLS`,
  because row-level security is off for it.
- **Belt and braces.** Row-level security is a second guard, not the only one. Every query still
  names the owner in its `WHERE` clause, and the tests prove both: one user's transaction cannot
  read, update or delete another's row, run under `SET ROLE` to a non-superuser role so the test
  means something in a superuser container.

### 5. Credentials only go one way: in

- **Write-only API.** A credential is set, replaced or removed. Reading it back gives only
  metadata: whether it is set, when, its kind, and a masked hint of at most the last 4 characters.
  The value never returns to a browser, a GraphQL response, an assistant or an export.
- **Never an assistant's** (spec 107 FR-029). No MCP tool sets, reads or uses a credential
  directly. An assistant may learn only that a connection exists, and may start a job that uses
  the credential server-side under the person's own permissions.
- **Never logged.** Credentials are held in a `SecretString`:
  - it has no `Debug` or `Display` and is zeroed when dropped;
  - tracing, errors, telemetry spans and job state messages carry only the credential kind and
    outcome;
  - a test sends a known value through each code path and fails if it appears in any captured
    log line, span or error.
- **Plain about what it is.** The Connections page says exactly what each credential grants. A
  D&D Beyond `CobaltSession` cookie is a full sign-in to that account, not a scoped key, and the
  page says so, with how to remove it and that it expires.

### 6. Every integration declares where it may go

Each third-party integration is an adapter behind a small port. It declares:

- **Its connection kind** for the Connections page (spec 114), and whether that kind holds a
  credential or only a public identifier such as a D&D Beyond username.
- **An allow-list of exact hosts and path shapes.** The server fetches nothing else:
  - no user-supplied host;
  - no redirect that leaves the list;
  - no private, loopback or link-local addresses after resolution.
- **Limits:** a connect and total timeout, and a response size cap.
- **How a credential travels:** as a header or cookie on the allowed request only, never in a URL
  or query string.
- **A runtime feature flag**, listed in the admin Features section (spec 115).
- **Failures as states, not loops.** A refused or expired credential ends the job with a reason
  the person can act on ("update it on Connections"). It is never retried automatically.
- **Telemetry** under Principle VII: the integration, the outcome and the timing. Never a URL with
  an identifier, a username or a credential.

## Consequences

- **A blob copied across users is useless,** so a stolen database dump alone yields nothing
  usable. With the KEK as well it yields everything; the KEK is kept apart from the database and
  from the instance secret. A KMS-held
  KEK is the next step if that ever matters, and the port allows it.
- **Rotating the KEK becomes possible** for sealed credentials, and is cheap: only the DEKs are
  re-wrapped.
- **A query bug cannot cross users** on the credentials table where the role is set up correctly.
  The superuser warning makes a wrongly set-up instance visible instead of silently unprotected.
- **The compose and e2e change touches every stack once.** Self-hosters who connect as `postgres`
  through their own setup keep working, but without row-level security until they switch, and the
  warning tells them.
- **One more thing to remember in code:** reading `user_credentials` outside a transaction that
  set `app.current_user_id` returns nothing. That failure is safe, and the tests make it loud.

## Alternatives considered

- **`pgcrypto` in SQL.** Rejected: keys and plaintext appear in statements, logs and
  `pg_stat_statements`.
- **Our own `v2` format in `crypto.rs`.** Rejected once shared spec 021 showed `mbr-seal`
  already does this; a second implementation is how two drift apart (the reason `crypto.rs`
  exists).
- **Keep `v1` for user credentials.** Rejected: no owner binding and no rotation, which are the two
  things a credential a user lends needs most.
- **A key derived from the user's password.** Rejected: jobs run while the person is signed out,
  and password resets would destroy every credential.
- **HashiCorp Vault or a cloud KMS now.** Deferred: self-hosted first means no new required
  service. The `KeyEncryptionKey` port leaves the door open.
- **Row-level security on every table now.** Deferred: worth considering for other personal data,
  but each table needs its own policy and audit. This ADR sets the pattern on the table that needs
  it most.
- **Store nothing and ask for the credential each time.** Rejected for D&D Beyond: resyncing at any
  time (spec 118) is the point, and asking each time trains people to paste session cookies
  around.

## Compliance

A change follows this ADR when it:

- stores a third-party credential only in `user_credentials`, sealed with `mbr-seal`;
- reads it only in a transaction that set `app.current_user_id`;
- never returns, logs or hands the credential to an assistant;
- declares an allow-list, limits, a flag and telemetry for the integration;
- carries the tests named above: AAD mismatch, cross-user row-level security under a non-superuser
  role, and log scrubbing.

## Implementation notes

- **Spec 118** (D&D Beyond import) is the first integration under this ADR. The `CobaltSession`
  sign-in is sealed with `mbr-seal` v0.3.0 (taken by tag in `thunderforge-server` only) behind a
  small `SecretSealer` port (`crates/thunderforge-server/src/secret_sealer.rs`), bound as
  `RecordBinding { table: "user_credentials", id: <kind>, tenant: Some(&user_id),
  schema_version: 1 }`. The key ring is `KeyRing::from_env()`: `MASTER_KEY`, `MASTER_KEY_FILE` or
  `MASTER_KEY_BASE64`, with `MASTER_KEY_VERSION` and `MASTER_KEY_V<n>` for rotation.
- `user_credentials` is under ENABLE and FORCE row-level security. Transactions set
  `app.current_user_id` with `set_config(..., true)` through a local `begin_as`, the same shape as
  `mbr-store-postgres`'s, kept local because `PgStore` owns its own pool and that crate turns on
  sqlx's `tls-rustls-aws-lc-rs` beside the server's `tls-rustls-ring`.
- The server warns at start-up when its role is a superuser or has `BYPASSRLS`. The cross-user
  test runs under `SET LOCAL ROLE` to a non-superuser probe role.
- Section 4's second half, moving compose, the dev stack, the e2e stacks and the test harness off
  the `postgres` superuser, is its own follow-up spec (owner, 2026-12-18).
