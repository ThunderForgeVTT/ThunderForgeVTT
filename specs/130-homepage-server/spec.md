# Feature Specification: The Homepage Runs on Our Own Server

**Feature Branch**: `130-homepage-server`

**Created**: 2026-12-29

**Status**: Draft

**Input**: Project owner, 2026-12-29: "is nginx worth it for our container or
maybe we should switch to caddy or pure rust driven? using axum / tower to
match the backend", then, after the options were compared: "Push for axum for
longterm".

## Clarifications

### Session 2026-12-29

Decided by the project owner:

- **The homepage moves off nginx, onto a small server of our own built with
  Axum and Tower**, the stack the game server uses. Caddy was considered and
  is not used.

Proposed with that decision, and open to the owner's correction in review:

- **It is its own small app**, never part of the game server. The homepage
  stays up when the game server is down, and the reverse.
- **It is a replacement, not a redesign.** Visitors see no change, and
  operators keep every signal they have.
- **Nothing is urgent.** nginx keeps serving thunderforge.dev until the
  replacement passes the same checks.

## Context

thunderforge.dev serves the homepage at `/`, the browser demo at `/demo/`,
and a cached, read-only window onto the repository's GitHub stars at `/gh/`.
Only this site uses nginx. The game server already serves its own client,
and its own copy of the demo, without it.

What nginx does for the site has outgrown a configuration file:

- The template is 276 lines, and a 105-line shell script beside it signs
  GitHub App tokens and reloads nginx every 50 minutes. No automated test
  exercises that signing.
- The rule for which telemetry tier an endpoint gets exists twice: once in
  the project's shared policy code, and once as nginx patterns. The two have
  to be kept in step by hand.
- The demo's serving rules also exist twice, and already differ: the game
  server tells browsers to check the demo's page on every visit, and nginx
  says nothing about it.

What nginx gives us that has to be rebuilt: the GitHub cache that serves the
last good answer when GitHub fails, an access log that holds no visitor,
connection metrics, and precompressed files.

Speed is not a reason for this change.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A visitor notices nothing (Priority: P1)

Someone opens thunderforge.dev, reads the page, and starts the demo. Every
address, picture, script and protection works as it did the day before.

**Why this priority**: The site is the project's front door. A replacement
that changes what visitors get is a regression, whatever it improves inside.

**Independent Test**: Run one set of serving checks against today's image and
against the new one, and compare the answers.

**Acceptance Scenarios**:

1. **Given** the same built files, **When** each address in the serving
   checks is requested from both images, **Then** status, content type,
   security headers, caching rules and redirects match, apart from the
   differences this spec names.
2. **Given** a browser that accepts brotli, **When** it asks for a hashed
   script, stylesheet or engine file, **Then** it gets the precompressed
   copy, typed as the original; a browser that does not accept brotli gets
   content it can read.
3. **Given** an address under `/demo/` that is not a file, **When** it is
   opened, **Then** the demo's page answers. An unknown address elsewhere on
   the site, or a missing hashed file, answers 404.
4. **Given** a visitor who returns after a deploy, **When** they open the
   homepage, **Then** they see the new version on that visit, and download
   again only the files that changed.

---

### User Story 2 - The stars keep showing when GitHub does not answer (Priority: P1)

The homepage's star chart reads the repository, its contributors and its
stargazers through the site. GitHub is asked rarely, and when it fails or
limits us, visitors keep seeing the last good answer.

**Why this priority**: This is the part nginx does best and the part with a
credential in it. Getting it wrong breaks the chart or exposes a token that
can write to the repository.

**Independent Test**: Point the server at a stand-in for GitHub, then make it
answer, fail, slow down and refuse, and read what visitors get each time.

**Acceptance Scenarios**:

1. **Given** a cached answer less than ten minutes old, **When** a thousand
   visitors ask for it, **Then** GitHub is not asked.
2. **Given** an expired answer and many visitors at once, **When** they ask,
   **Then** GitHub is asked once, and visitors get the older answer meanwhile.
3. **Given** a last good answer less than a week old, **When** GitHub
   errors, times out or rate-limits us, **Then** visitors get that answer.
4. **Given** a visitor who adds a query string, another method or another
   path, **When** they ask, **Then** nothing of theirs reaches GitHub.
5. **Given** GitHub App credentials, **When** a token nears its end, **Then**
   a new one is in use before the old one expires, with no restart and no
   failed visitor request.
6. **Given** no credentials, or ones GitHub refuses, **When** the server
   starts, **Then** the site is served anyway and the chart shows
   contributors only, as today.

---

### User Story 3 - The operator still knows when the site is in trouble (Priority: P2)

The project owner watches the Landing dashboard and gets an alert when the
site is down or failing.

**Why this priority**: The alerts and most panels read names that belong to
nginx. They would go quiet at the switch, and a silent alert looks the same
as a healthy site.

**Independent Test**: Run the new image beside the monitoring rules, stop it
and make it fail, and confirm each alert fires and each panel has data.

**Acceptance Scenarios**:

1. **Given** the new server is live, **When** the Landing dashboard is
   opened, **Then** every panel that had data before the switch has data.
2. **Given** the site is down, or over 1 % of requests fail with a server
   error, **When** the alert's waiting time passes, **Then** it fires.
3. **Given** any request, **When** its log line is read, **Then** it holds
   the time, method, path, status, bytes, duration, cache result and the
   referrer's origin, and nothing that identifies the visitor.

---

### User Story 4 - A rule is changed once (Priority: P2)

A maintainer changes which endpoints count as the project's own, or how the
demo is served. They change it in one place, and the homepage and the game
server both follow.

**Why this priority**: This is the lasting gain of the move. It matters less
than keeping the site whole during it.

**Independent Test**: Change the shared rule in one place and see the tests
of both servers respond.

**Acceptance Scenarios**:

1. **Given** the telemetry tier rule, **When** the repository is searched,
   **Then** one definition is found, and both servers use it.
2. **Given** the demo's serving rules, **When** the same request is made to
   the homepage's server and to a game server offering the demo, **Then**
   caching, content type and telemetry restrictions match.
3. **Given** an operator turns telemetry off or redirects it, **When** either
   page is loaded, **Then** its served configuration and its restrictions
   follow the same settings, by the same names, as today.

---

### User Story 5 - The switch can be undone (Priority: P3)

The owner deploys the new image, and can go back to the previous one if
something was missed.

**Why this priority**: The checks should make this unnecessary. It is what
makes the switch safe to try.

**Independent Test**: Deploy the new image to a test environment, return to
the old one, and confirm the site and its monitoring work after each step.

**Acceptance Scenarios**:

1. **Given** the new image is live, **When** the previous image is restored,
   **Then** it runs with the same settings and secrets, with no other change
   needed for the site to work.
2. **Given** a deploy of either image, **When** it rolls out, **Then**
   requests already being answered finish.

### Edge Cases

- **A cold cache while GitHub is down**: with no last good answer to give,
  the chart's request fails quickly and the page shows what it can.
- **GitHub answers slowly**: a visitor waits a bounded time, and pages and
  files are unaffected.
- **A private key that is not valid**: logged without the key, retried, and
  the site is served meanwhile.
- **A stargazers page that is not 1 to 99**: refused, without asking GitHub.
- **Paths that try to leave the served folder**, encoded or not: never served.
- **Requests for part of a file, or for headers only**: answered as today.
- **A visitor who already has the current file**: told so, without the bytes.
- **An invalid telemetry endpoint or sample rate**: the site still starts,
  and never sends more than the anonymous tier would.
- **The demo's files are missing from the image**: the image check fails
  before release; the homepage itself is still served.
- **One request makes the server fail internally**: that request gets an
  error, and the others are unaffected.

## Requirements *(mandatory)*

### Functional Requirements

**Serving the site**

- **FR-001**: The site MUST be served by a small standalone server of the
  project's own. It MUST NOT need the game server, a database or any other
  service to start or to serve pages.
- **FR-002**: The built pages MUST stay ordinary files beside the server,
  in a folder chosen when it starts, and MUST NOT be built into it.
- **FR-003**: Every address that works today MUST keep working, with the same
  status, content type and redirect. Redirects MUST NOT name the internal
  port or scheme.
- **FR-004**: Every security header sent today MUST be sent with the same
  value or a stricter one that breaks nothing on either page. Error answers
  are included where they carry one today.
- **FR-005**: Hashed files MUST be kept by browsers for a year. Pages and
  the file naming the current engine MUST be checked on every visit. The
  served telemetry configuration MUST never be stored.
- **FR-006**: Precompressed copies MUST be sent to browsers that accept them.
  Other compressible content MUST be compressed at least as well as today.
- **FR-007**: The server MUST answer a health check that is not logged and
  does not depend on GitHub.
- **FR-008**: On shutdown, the server MUST stop taking new requests and
  finish the ones in progress within a bounded time.

**The GitHub window**

- **FR-009**: The site MUST offer exactly the three read-only GitHub answers
  it offers today: the repository, its contributors, and its stargazers by
  page (1 to 99). Everything else under `/gh/` MUST be refused.
- **FR-010**: Only the project's own fixed requests MUST reach GitHub. No
  query, header, cookie or body from a visitor may be passed on.
- **FR-011**: A good answer MUST be reused for ten minutes, and an error for
  one minute. The last good answer MUST be served for up to a week when
  GitHub errors, times out or limits us.
- **FR-012**: Simultaneous requests for one expired or missing answer MUST
  cause at most one request to GitHub.
- **FR-013**: The cache MUST have a size limit.
- **FR-014**: The server MUST authenticate with a GitHub App, or a plain
  token, or nothing, in that order, using the settings that exist today. App
  tokens MUST be limited to the one repository and renewed before they expire.
- **FR-015**: No token or key may appear in an answer, a log line, a metric,
  an error message or the image.
- **FR-016**: Token signing, renewal, refusal and retry MUST be covered by
  automated tests that do not contact GitHub.

**Telemetry and monitoring**

- **FR-017**: The server MUST take the telemetry switch, endpoint and sample
  rate from the settings that exist today, on by default, and produce the
  same served configuration and page restrictions from them.
- **FR-018**: The rule that decides an endpoint's tier, the shape of the
  served configuration and the demo's serving rules MUST each have a single
  definition, used by this server and the game server.
- **FR-019**: Where the two servers' demo rules differ today, the plan MUST
  list each difference and which behaviour is kept. The demo's page is to be
  checked on every visit, as the game server already does.
- **FR-020**: Every request except health checks MUST produce one
  structured log line with today's fields. It MUST NOT hold an address, a
  forwarded address, a user agent, a query string, or more of the referrer
  than its origin.
- **FR-021**: The server MUST report whether it is up, its requests and its
  connections, reachable by the monitoring system and not by the public.
- **FR-022**: Every Landing dashboard panel and alert that reads an nginx
  name MUST be moved in the same change, and MUST work for both images while
  either can be live.

**Proof and removal**

- **FR-023**: One set of serving checks MUST run against both images. The new
  image MUST NOT go live until it passes everything the old one passes,
  except for differences this spec or its plan names.
- **FR-024**: The feature MUST have its own named test slice, and the server
  MUST be built and checked by CI.
- **FR-025**: The nginx configuration, its shell script and its checks MUST
  be removed once the owner accepts the new image in production, and not
  before.
- **FR-026**: The decision and the options rejected MUST be recorded as an
  architecture decision before implementation starts.

### Key Entities

- **Site files**: the built homepage and demo, with their precompressed
  copies. Read-only while the server runs.
- **GitHub answer**: one of the three allowed answers, with when it was
  fetched and whether it was good. Kept per running copy, lost on restart.
- **GitHub credential**: a short-lived token and its expiry, or a fixed
  token, or none. Never leaves the server except to GitHub.
- **Telemetry settings**: on or off, endpoint and sample rate, from which the
  tier, the served configuration and the page restrictions follow.
- **Request record**: one log line per request, holding no visitor.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100 % of the shared serving checks pass on both images, with
  every accepted difference written down.
- **SC-002**: The homepage's and the demo's browser tests give the same
  results against the new server as against the old one.
- **SC-003**: With GitHub unreachable for 24 hours, a running site keeps
  showing the stars it last had.
- **SC-004**: A thousand simultaneous requests for one expired GitHub answer
  cause one request to GitHub.
- **SC-005**: Both alerts fire in a rehearsal of each failure, and no
  dashboard panel loses its data at the switch.
- **SC-006**: A search of a day's logs finds no visitor address, user agent
  or query string, and no credential.
- **SC-007**: Pages and files reach visitors no more slowly than today, at
  the median and for the slowest 5 %, under the same load. *Accepted miss,
  decided by the owner on 2026-12-31: the uncompressed script's median is
  0.27 ms against nginx's 0.23 ms. Anything under a second is fine there, and
  every current browser gets the compressed copy, which passes.*
- **SC-008**: The image is no larger than today's, and the running server
  uses no more than 64 MB of memory under that load.
- **SC-009**: Changing the telemetry tier rule or a demo serving rule takes
  an edit in one place.
- **SC-010**: Going back to the previous image takes one deploy and no change
  to settings or secrets.

## Out of Scope

- Changing what the homepage or the demo looks like or does.
- New GitHub data, or signing in on the homepage.
- Serving the homepage from the game server, or the game server's pages here.
- HTTPS certificates, which the gateway in front of the site handles.
- Moving other services, such as the telemetry gateway.

## Assumptions

- The gateway in front of the site keeps handling HTTPS and public addresses.
- The settings and secrets keep today's names, so the deployment changes only
  its image and its monitoring parts.
- Monitoring names may change, as long as the dashboard and alerts change
  with them. Copying nginx's names is not a goal.
- The GitHub App keeps its current permissions. GitHub requires write access
  to list stargazers, which is why FR-010 and FR-015 are strict.
- Losing the GitHub cache on restart is acceptable, as it is today.
- This adds nothing an assistant or a player can do in the app, so the
  assistant and app parity rule does not apply.
- The deployment files live in the owner's infrastructure repository. The
  change there is part of the rollout, and needs the owner's go-ahead.
