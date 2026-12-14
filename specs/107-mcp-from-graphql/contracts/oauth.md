# Contract: authorisation (the stopgap of research R7)

All endpoints are served by the ThunderForge server, outside
`/api/graphql`'s session requirement, and refuse with `403` while
`feature.ai_assistants` is off. Rate limited per IP like sign-in.

## Discovery

`GET /.well-known/oauth-protected-resource` (also under `/mcp/`):

```json
{ "resource": "<origin>/mcp",
  "authorization_servers": ["<origin>"],
  "scopes_supported": ["world:read","lore:write","characters:write","items:write","objectives:write","source:write"],
  "bearer_methods_supported": ["header"] }
```

`GET /.well-known/oauth-authorization-server`:

```json
{ "issuer": "<origin>",
  "authorization_endpoint": "<origin>/oauth/authorize",
  "token_endpoint": "<origin>/oauth/token",
  "registration_endpoint": "<origin>/oauth/register",
  "revocation_endpoint": "<origin>/oauth/revoke",
  "response_types_supported": ["code"],
  "grant_types_supported": ["authorization_code","refresh_token"],
  "code_challenge_methods_supported": ["S256"],
  "token_endpoint_auth_methods_supported": ["none"],
  "client_id_metadata_document_supported": true,
  "scopes_supported": [ "…as above…" ] }
```

## Registration

`POST /oauth/register` (RFC 7591): accepts `client_name`,
`redirect_uris` (https, or http on loopback, or a private-use scheme),
`grant_types`, `response_types`, `token_endpoint_auth_method: "none"`.
Returns `client_id`. Refuses confidential clients and wildcard redirects.

A `client_id` that is an `https` URL is treated as a client ID metadata
document: fetched once (1 MiB, 10 s, no redirects, cached 24 h), its
`client_id` must equal the URL.

## Authorise

`GET /oauth/authorize?response_type=code&client_id&redirect_uri&state&code_challenge&code_challenge_method=S256&scope&resource`

- Validates client, exact redirect, S256, `resource = <origin>/mcp`.
  Errors before the redirect is trusted render a plain error page; after,
  redirect with `error=`.
- Creates an `assistant_consent_requests` row; `302` to
  `/connect/assistant?request=<id>` (the web app; sign-in first if needed,
  returning there).
- The web page approves or declines through GraphQL (contracts/graphql.md);
  the server then `302`s to `redirect_uri?code=…&state=…` or
  `?error=access_denied&state=…`.

## Token

`POST /oauth/token` (form):
- `grant_type=authorization_code&code&redirect_uri&client_id&code_verifier`
  → `{access_token, token_type: "Bearer", expires_in: 3600, refresh_token, scope}`.
  A code is single use; a second use revokes the connection.
- `grant_type=refresh_token&refresh_token&client_id` → a new pair; the old
  refresh token is replaced; reusing a replaced one revokes the connection.
  Scopes never widen.
- Refused when the connection is revoked, idle 90 days, or the access gate
  says no.

## Revoke

`POST /oauth/revoke` (RFC 7009): `token`, `client_id`; always `200`.
Revoking a refresh token ends the connection.

## Verification on `/mcp`

The bearer layer hashes the token, finds a live access token and its live
connection (cached 5 s), and inserts `McpGrant { connection_id, user_id,
client_name, scopes, worlds }` into the request extensions, read by the
tool executor through `identity_from_context`.
