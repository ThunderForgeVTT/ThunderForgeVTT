/**
 * Spec 107 T007: the e2e MCP client's PKCE helpers against RFC 7636.
 * Plain `node --test` (Vitest owns `src/`, Playwright owns `e2e/`).
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import { codeChallengeS256, codeVerifier } from "./mcpClient.ts";

test("S256 challenge matches RFC 7636 appendix B", () => {
  assert.equal(
    codeChallengeS256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
    "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
  );
});

test("a verifier is 43 unreserved characters, fresh each time", () => {
  const first = codeVerifier();
  assert.match(first, /^[A-Za-z0-9\-._~]{43}$/);
  assert.notEqual(first, codeVerifier());
});
