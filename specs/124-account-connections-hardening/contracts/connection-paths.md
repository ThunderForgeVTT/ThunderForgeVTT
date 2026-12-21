# Contract: Every Connection Path Refuses Anyone but Its Owner

Every path below MUST pass the four probes, each as a test in the server's
suite (FR-007). A new connection kind or path MUST be added to this table
with its tests before it ships.

**Probes**

- **P1 Stranger**: another signed-in person names the target.
- **P2 Stranger's assistant**: another person's assistant, granted the same
  world, names the target.
- **P3 Administrator**: an administrator who is not the owner names it
  (only for paths not marked admin).
- **P4 After the end**: the owner revokes the connection, is disabled, is
  removed from the world, or deletes their account; the next use is refused.

**Expected for P1–P3**: the same answer, word for word, as for a random id
of the same kind; a `connection_refusals` row; nothing changed; the owner's
connection unaffected. **Expected for P4**: refused within 1 second, on
every process.

| Kind | Path | P1 | P2 | P3 | P4 |
|---|---|:-:|:-:|:-:|:-:|
| assistant | `myAssistantConnections` (+ `recentCalls`, `usage`) | ✓ | ✓ | ✓ | revoke, disable, delete |
| assistant | `revokeAssistantConnection` | ✓ | ✓ | ✓ | — |
| assistant | consent request open/approve/decline | ✓ | ✓ | ✓ | expiry |
| assistant | `/mcp` bearer, any tool | — | — | — | revoke, `/oauth/revoke`, disable, world removal, delete |
| assistant | `/oauth/token` (code, refresh) | other client | — | — | revoke |
| local_ai | `myLocalAiKeys`, `revokeLocalAiKey` | ✓ | ✓ | ✓ | delete |
| local_ai | `generateImage` (never routed to another's suite) | ✓ | ✓ | — | revoke key |
| local_ai | `imageGenerationJob`, subscription | ✓ | ✓ | ✓ | — |
| local_ai | `cancel/accept/discardGeneratedImage` | ✓ | ✓ | ✓ | — |
| local_ai | `imageCandidateLink`, link GET, `/{job}/candidate` | ✓ | ✓ | ✓ | revoke |
| local_ai | worker `claim` | other key | — | — | revoke mid-poll, disable |
| local_ai | worker `progress`, `fail`, upload ticket | other key | — | — | revoke |
| local_ai | admin `imageGenerationRecord` | — | — | without a case on that picture | — |
| dndbeyond | `myDndBeyondConnection`, set/remove username, session | ✓ | ✓ | sees existence only | delete |
| dndbeyond | `startDndBeyondImport` on another's character | uses the importer's session, never the owner's | ✓ | — | — |
| dndbeyond | job, review, plan, accept, cancel, subscription | ✓ | ✓ | ✓ | — |
| dndbeyond | `actorDndBeyondImportJobs` | own only | own only | ✓ | — |
| discord | (spec 123) link, unlink, companion requests | ✓ | ✓ | ✓ | unlink, delete |

**Rate limit**: a person past 30 refusals in 10 minutes gets the instance's
rate-limit answer on connection paths until the window passes; tested once
per path family (GraphQL, MCP, worker, candidate route).
