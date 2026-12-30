# Running your own instance

`compose.yml` is the whole install: the ThunderForge server, its PostgreSQL
database, RustFS object storage for uploads, and Mailpit, which catches the
mail the instance sends. This page covers what it puts on your machine's
network and how to reach the parts it keeps to itself.

## What is published

Only the app. After `docker compose up -d --build` the one address is
**http://localhost:42080** (`THUNDERFORGE_PORT` moves it; move
`THUNDERFORGE_PUBLIC_URL` with it).

The database, storage and Mailpit are reachable by the app inside the
stack's own network and from nowhere else. Nothing about running the
instance needs them on the host.

## Reaching the backing services

For a one-off command, go through compose. No container has a fixed name, so
use the service name:

```sh
docker compose exec postgres psql -U postgres thunderforge
docker compose exec postgres pg_dump -U postgres thunderforge > backup.sql
```

When you want them on the host, add `compose.ports.yml`:

```sh
docker compose -f compose.yml -f compose.ports.yml up -d
```

| Service    | Address                | What for                                            |
| ---------- | ---------------------- | --------------------------------------------------- |
| Mailpit    | http://127.0.0.1:42825 | every mail the instance sends, delivered nowhere    |
| Mailpit    | 127.0.0.1:42025        | its SMTP port                                       |
| PostgreSQL | 127.0.0.1:42432        | the database (user `postgres`, password `password`) |
| RustFS     | 127.0.0.1:42900        | object storage for uploaded images                  |

Every one binds `127.0.0.1`, so none is reachable from another machine.
`THUNDERFORGE_POSTGRES_PORT`, `THUNDERFORGE_RUSTFS_PORT`,
`THUNDERFORGE_MAILPIT_SMTP_PORT` and `THUNDERFORGE_MAILPIT_UI_PORT` move
them. Run the same command without `-f compose.ports.yml` to take them away
again.

## Mail while you try it out

The first-run wizard asks how the instance sends mail. For a local try,
answer with host `mailpit`, port `1025`, no security, then add
`compose.ports.yml` to read what arrives at http://127.0.0.1:42825. A real
table points the same step at a real mail relay.

## Upgrading from an earlier install

Before this change `compose.yml` published PostgreSQL on 42432, RustFS on
42900 and Mailpit on 42025 and 42825, on every interface, and named its
containers `thunderforge-app-*`. If a script of yours used those ports, add
`compose.ports.yml`: the numbers are the same, now on `127.0.0.1`. If it used
`docker exec thunderforge-app-postgres`, use
`docker compose exec postgres` instead. Your data is untouched; the volumes
keep their names.

## D&D Beyond import

People can bring a character in from its D&D Beyond link (see
[the guide](dndbeyond-import.md)). It is off until you switch on **D&D
Beyond import** under Admin → Instance → Features
(`feature.dndbeyond_import`), which needs **Sheet import** on too. Your
server downloads only the sheet a person asked for, at their request.

To let people import characters that are not public, give the server a
master key, its own secret (ADR-125): `MASTER_KEY` (64 hex characters, from
`openssl rand -hex 32`), `MASTER_KEY_FILE` (a path to a file holding it,
mode 0400) or `MASTER_KEY_BASE64`. Keep it apart from `THUNDERFORGE_SECRET`
and back it up: without it, saved sign-ins cannot be opened, and people
paste theirs again. Without a key, public characters still import.

If the server's database role is a superuser or has `BYPASSRLS`, it logs a
warning at start-up: row-level security does not apply to it, so the
credential table's last guard is off. Connect as an ordinary role that owns
nothing it does not need.

## Image generation

People on your instance can make pictures on their own graphics cards with
ThunderForge's [local AI suite](local-ai-suite.md). Your server never runs a
model: it only queues requests and stores the pictures people keep. It is
off until you switch on **Image generation** under Admin → Instance →
Features (`feature.image_generation`).

**Consistent pictures** (`feature.picture_references`) is a second switch
under it, also off until you turn it on. It lets people keep approved
reference pictures of the characters and locations they may already change,
and paint new pictures from them. Turning it off keeps the ones already
approved, unused, until you turn it on again. Your instance stores these
pictures like any other upload, and they can be reported and taken down like
any other.

The same page's "Image generation" group sets the limits. Each can also be
fixed by an environment variable, which then wins:

| Setting | Variable | Default |
| --- | --- | --- |
| How long one picture may take, in seconds | `THUNDERFORGE_IMAGEGEN_TIMEOUT_SECONDS` | 180 |
| Pictures one person may have in the making at once | `THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER` | 1 |
| Pictures one person may make a day | `THUNDERFORGE_IMAGEGEN_DAILY_PER_USER` | 40 |
| Pictures the whole instance may make a day | `THUNDERFORGE_IMAGEGEN_DAILY_PER_INSTANCE` | 300 |
| Words a description may not contain, one per line | `THUNDERFORGE_IMAGEGEN_REFUSED_TERMS` | none |

Admin → Image generation shows how many pictures each world made a day
and how each ended, never who asked or what for, and the suites connected
now. Anyone who sees a generated picture can report it from its
**Generated** mark (or through their assistant), and the report appears
under **Reported pictures** with the reasons given. Only from an open
report can you open the picture's record (its description, model and
seed): you are asked first, because the person who asked for the picture
is told that an administrator read its description. Each opening is
recorded on the report. Close the report when you are done. A picture
someone used is an ordinary image: a takedown hides it exactly as it
would an upload.
