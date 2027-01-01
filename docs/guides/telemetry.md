# Telemetry

ThunderForge reports anonymous diagnostics by default. This page says
exactly what, where it goes, and how to send it somewhere else or turn it
off. Each takes one environment variable and a restart, and turning it
off can also be done with one switch in the admin settings; nothing needs
rebuilding.

## Why it is on

ThunderForge is self-hosted. When it breaks on your instance, we only find
out if somebody tells us, and most people who hit a bug just leave. The
default lets us see what goes wrong everywhere, not only on the instances
we run. It is anonymous so that this costs you and your players nothing,
and it is yours to change.

## The three settings

| You set | What happens |
| --- | --- |
| nothing | Anonymous diagnostics go to `https://telemetry.thunderforge.dev`. |
| `OTEL_EXPORTER_OTLP_ENDPOINT=<your collector>` | The server's telemetry goes to your collector, in full, and none of it to us. |
| `THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT=<your collector>` | Your players' browsers report to your collector, and none of it to us. |
| `TELEMETRY=false` | Nothing is sent anywhere. Browsers do not even load the telemetry code. |
| the **Telemetry** switch in the admin settings, off | Nothing is sent from the server's next export, and browsers load no telemetry code from their next page. No restart. `TELEMETRY=false` overrides it. |

The server and browser endpoints are separate. If you set only one, the
other still reports to us anonymously; the startup log and the admin
settings show both destinations.

## What we receive, when it comes to us

Only this, and the list is enforced in code, by the sender
(`crates/thunderforge-telemetry-policy` and `packages/telemetry`) and again
by our endpoint, from the same crate:

- **Errors**: the error's type and its message and stack, with emails,
  tokens and other personal details removed by the same rules as feedback
  reports (`config/feedback-redaction.json`), and cut to a fixed length A
  panic the server contained is an error like any other: its message is
  passed through the same rules, with the file and line it happened at.
- **Timings**: how long requests, GraphQL operations, database waits,
  page loads and the board's engine take; frame rates.
- **Counts**: requests, GraphQL operations by their field name, world
  events by kind, rolls by visibility, open connections, backplane
  deliveries, character sheets brought in (by game system, sheet reader and
  outcome) with how many of their fields were read, the GM's decisions
  on the content they bring, world links joined (by outcome, such as
  joined or expired), new worlds' starting maps applied or failed, roll
  feeds cleared, how many edge walls a map import added, and pictures
  made on local AI suites (by outcome and a fixed reason, how long they
  took, how many are in the making and how many suites are connected;
  never what was asked for), generators shared with worlds (shares
  started, changed, paused, resumed or ended, with a fixed reason for the
  ending; requests through a share by outcome, such as admitted, awaiting,
  approved, declined, lapsed or refused for a fixed reason; never who
  shared, who asked, the world or the description), characters imported from D&D Beyond (by
  outcome and a fixed reason, and whether a saved sign-in was used; sign-ins
  saved, removed, used or refused, by that word alone; never a username,
  link or character), requests refused because they asked for someone
  else's connection (by the kind of connection and a fixed name for the
  path; never who asked or what they asked for), and the Discord companion's
  work (commands from Discord by kind and outcome, with a fixed reason when
  refused; posts by kind and whether they were queued, not chosen, sent,
  dropped, not deliverable or too old to send; worlds registered or
  unregistered; never a Discord id, name, server, channel, world or message),
  saving throws called and rolled (by outcome, such as success, failure,
  automatic failure or awaiting a modifier), damage and condition offers (by
  kind and whether they were made, taken, declined or applied), how much of
  a world's rules the engine runs (the share of its spells, monster
  abilities, items and conditions that run, run partly or need a ruling;
  never an entry's name, its text, the world or a roll), and the server's
  own resilience: panics it contained, by where they were contained (a
  request, a GraphQL operation, a socket, an assistant's call, a background
  loop, off-thread work, or elsewhere); requests it refused, by a fixed
  reason (too large, too busy, too slow, the database unavailable, or the
  query budget it exceeded, such as depth or aliases); and background loops
  restarted, by the loop's fixed name; never a message, path, query or
  input.
- **Versions and coarse environment**: the ThunderForge version, the
  operating system family and CPU architecture, the browser family and
  major version, a mobile flag, and bucketed screen width, memory and core
  count.
- **Steps reached** in the demo, on the landing and in bringing a character
  sheet in; first-session steps (a world link made, revoked or followed, a
  world created, a map imported, mail settings saved, a hero opened from
  the players page), each with only a bucket or a choice, never a value
  typed in; and page views by route pattern (`/world/:worldId/play`, never
  the id itself).
- **A random install id**: a random UUID made the first time your server
  starts, stored in your database (`instance_settings`,
  `system.telemetry_instance_id`), and never changed. It is made from nothing
  about your machine. It lets us tell one instance with fifty errors from
  fifty instances with one each. Delete the row for a new one.
- **A random browser session id** that is forgotten when the tab closes.

## What our endpoint adds

Our endpoint at `telemetry.thunderforge.dev` labels each report before it
is stored, so we can tell where it came from:

- whether it came from our own sites, from a browser on a ThunderForge we
  don't run, or from a server;
- for a browser, the domain of the site it was on (your site's domain,
  for your players), never the page's path;
- your install's random id, after checking it is one;
- the ThunderForge version;
- the browser family and major version, from the `User-Agent` header,
  which is then discarded;
- the country, when our network edge supplies it. If it does not, no
  country is recorded; we never work one out from your address.

Your IP address is used only in the endpoint's memory, to limit how fast
one sender can post. It is never logged, stored, or passed on. Reports
that break the rules above, or come too fast, are dropped and only
counted.

## What we never receive

- Anything anyone types, rolls, names or uploads: chat, names of worlds,
  characters or tokens, notes, dice results, file names, GraphQL variables.
- Emails, usernames, or user, world, character, scene or token ids.
- IP addresses (used in memory to rate-limit, as above, and never kept),
  machine hostnames, container or Kubernetes names, full user agents,
  cookies.
- Your server's logs. Only error records built from the list above leave
  for us.

## Where it goes and how long it is kept

To `https://telemetry.thunderforge.dev`, the project's endpoint, which
labels and checks it as above and passes it to the project's
OpenTelemetry collector, both run by the ThunderForge maintainer. It is
stored in Loki,
Tempo and Prometheus and kept for 14 days. It is not sold or shared, and
it is used only to find and fix problems in ThunderForge.

## Sending it to your own collector

Set `OTEL_EXPORTER_OTLP_ENDPOINT` (and the other standard `OTEL_*`
variables you need) for the server, and
`THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT` for browsers. Your collector
then receives everything, not just the anonymous list: the server's full
logs and its spans with every attribute. That data stays on your
infrastructure. Your collector must accept OTLP/HTTP JSON from browsers
on your origin (CORS). If a reverse proxy in front of ThunderForge sets its
own `Content-Security-Policy` on `/demo/`, it must allow your collector's
origin in `connect-src` too.

## Turning it off

`TELEMETRY=false`. The server installs no exporter, `/telemetry.json`
answers `{"enabled":false}`, and no browser loads telemetry code.
`OTEL_SDK_DISABLED=true` also stops the server's export.

Or switch **Telemetry** off under Features in the admin settings. The
server keeps running and sends nothing from its next export,
`/telemetry.json` answers `{"enabled":false}`, and browsers load no
telemetry code from their next page. The switch only turns telemetry off:
with `TELEMETRY=false` set it is locked off and says so.

## Browser privacy signals

A browser with Global Privacy Control or Do Not Track set reports errors
only: no page views, steps, timings or traces.

## Checking it

The server's startup log names where telemetry is going. Your admin
settings show the same under **Telemetry**. The browser's requests are
visible in its developer tools, to `/v1/logs` and `/v1/traces` on the
endpoint shown.

## Serving the demo from a plain static host

The game server and thunderforge.dev's server send the demo's
`connect-src` header, built from the served config, so a redirected collector is allowed without
a rebuild. A plain static host that serves the built demo by itself sends
no such header, and then only the reporter's own checks limit where the
page posts. If you host the demo that way, have the host send
`Content-Security-Policy: connect-src 'self' data: blob: <your collector's origin>`
itself.
