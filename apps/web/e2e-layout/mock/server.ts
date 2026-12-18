import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import type { Page, Route } from "@playwright/test";
import { overrides } from "../fixtures/overrides";
import {
  executeMock,
  type Content,
  type MockContext,
  type Role,
} from "./generate";
import { repoRoot } from "../repo";

/**
 * Spec 104 (contracts/mock-graphql.md): everything a web-hosted page asks
 * the server, answered in the browser's own network layer.
 *
 * - `/api/graphql*`: executed against the real schema (`generate.ts`).
 * - `/api/authentication/*` and the other REST reads: `REST` below.
 * - anything else under `/api`, or any other origin: refused, and the test
 *   fails naming it, so no screen reaches a server by accident (FR-002).
 *
 * A GraphQL error is a test failure too, never an answer the page sees.
 */

export const USERS: Record<
  Exclude<Role, "signed-out">,
  { id: string; username: string; is_admin: boolean }
> = {
  player: {
    id: "01900000-0000-7000-8000-000000000001",
    username: "Wren",
    is_admin: false,
  },
  gm: {
    id: "01900000-0000-7000-8000-000000000002",
    username: "Morrow",
    is_admin: false,
  },
  operator: {
    id: "01900000-0000-7000-8000-000000000003",
    username: "Keeper",
    is_admin: true,
  },
};

const STRESS_NAME =
  "Ashenvalethornlanternhollowembercrownmiregalerookcindermarshfrostspire".slice(
    0,
    60,
  );

function sessionUser(ctx: MockContext) {
  if (ctx.role === "signed-out") return null;
  const user = USERS[ctx.role];
  return {
    id: user.id,
    username:
      ctx.content === "stress"
        ? `${user.username}${STRESS_NAME}`
        : user.username,
    email: `${user.username.toLowerCase()}@example.com`,
    role: user.is_admin ? "admin" : "user",
    is_admin: user.is_admin,
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-01T00:00:00Z",
  };
}

type RestAnswer = { status?: number; json?: unknown; file?: string };

function staticPack(file: string, fallback: unknown): RestAnswer {
  const at = path.join(repoRoot(), "apps/demo/public", file);
  return existsSync(at) ? { file: at } : { json: fallback };
}

/** REST reads, by path; `null` means "not answered here". */
function rest(
  pathname: string,
  method: string,
  ctx: MockContext,
): RestAnswer | null {
  if (pathname === "/api/authentication/session") {
    const user = sessionUser(ctx);
    if (!user) {
      return {
        status: 401,
        json: {
          status: "unauthenticated",
          message: "Not signed in",
          session: null,
        },
      };
    }
    return {
      json: {
        status: "authenticated",
        message: "Signed in",
        session: {
          authenticated: true,
          session_expires_at: "2027-01-01T00:00:00Z",
          account_disabled: false,
          user,
        },
        login_two_factor_challenge_id: null,
        requires_email_verification: false,
      },
    };
  }
  if (pathname === "/api/authentication/session/refresh") {
    return rest("/api/authentication/session", "GET", ctx);
  }
  if (pathname === "/api/authentication/setup/status") {
    return {
      json: {
        setup_required: ctx.setup === true,
        setup_completed: ctx.setup !== true,
        configured_oauth_providers:
          ctx.content === "empty"
            ? []
            : [
                {
                  provider_key: "github",
                  display_name:
                    ctx.content === "stress"
                      ? `GitHub ${STRESS_NAME}`
                      : "GitHub",
                },
                { provider_key: "keycloak", display_name: "Keycloak" },
              ],
        access_policy: "open",
        accepting_access_requests: false,
        required_settings: [],
        second_factor_confirmed: true,
        support_email: "support@example.com",
      },
    };
  }
  if (pathname === "/api/authentication/2fa/status") {
    return {
      json: { enabled: false, enforced: false, recovery_codes_remaining: 0 },
    };
  }
  if (pathname === "/api/authentication/2fa/history") {
    return { json: { entries: [] } };
  }
  if (pathname === "/api/systems") return staticPack("packs/systems.json", []);
  if (pathname === "/api/interface-packs")
    return staticPack("packs/interface-packs.json", []);
  const manifest =
    /^\/api\/(systems|interface-packs)\/([a-z0-9][a-z0-9_-]*)\/manifest\.json$/.exec(
      pathname,
    );
  if (manifest) {
    const dir = manifest[1] === "systems" ? "systems" : "interface";
    return staticPack(`packs/${dir}/${manifest[2]}/manifest.json`, {});
  }
  if (pathname === "/api/status") {
    return { json: { status: "ok", checks: [] } };
  }
  if (method === "GET" && pathname === "/api/user/data") {
    return { json: {} };
  }
  return null;
}

const AVATAR_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="#c9a25c"/><circle cx="32" cy="26" r="12" fill="#5c3b78"/></svg>';

export interface MockOptions extends MockContext {
  /** Called for a request nothing answers; the suite fails the test with it. */
  onUnanswered: (what: string) => void;
}

/** Install before navigating. */
export async function installMock(
  page: Page,
  options: MockOptions,
): Promise<void> {
  const ctx: MockContext = {
    content: options.content,
    role: options.role,
    setup: options.setup,
    flags: options.flags,
  };
  await page.route("**/*", async (route: Route) => {
    const request = route.request();
    const url = new URL(request.url());
    const local = url.hostname === "127.0.0.1" || url.hostname === "localhost";
    if (!local) {
      if (url.protocol === "data:" || url.protocol === "blob:")
        return route.continue();
      // Generated avatars, and the generator's own URLs (example.com, a name
      // reserved for exactly this): a fixed local drawing, no network.
      if (
        url.hostname === "api.dicebear.com" ||
        url.hostname === "example.com"
      ) {
        return route.fulfill({
          status: 200,
          contentType: "image/svg+xml",
          body: AVATAR_SVG,
        });
      }
      options.onUnanswered(`external request ${request.method()} ${url.href}`);
      return route.abort("blockedbyclient");
    }
    const pathname = url.pathname;
    if (
      pathname.startsWith("/api/graphql") ||
      pathname === "/api/admin/graphql"
    ) {
      if (request.method() !== "POST") {
        return route.fulfill({ status: 405, body: "" });
      }
      const body = request.postDataJSON() as {
        query: string;
        variables?: Record<string, unknown>;
        operationName?: string;
      };
      const result = executeMock(body, ctx, overrides);
      if (result.errors?.length) {
        options.onUnanswered(
          `GraphQL ${body.operationName ?? "(anonymous)"}: ${result.errors
            .map(
              (e) => `${e.message}${e.path ? ` at ${e.path.join(".")}` : ""}`,
            )
            .join("; ")}`,
        );
      }
      return route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify(result),
      });
    }
    if (pathname.startsWith("/api/")) {
      const answer = rest(pathname, request.method(), ctx);
      if (!answer) {
        options.onUnanswered(`REST ${request.method()} ${pathname}`);
        return route.fulfill({
          status: 404,
          contentType: "application/json",
          body: "{}",
        });
      }
      if (answer.file) {
        return route.fulfill({
          status: answer.status ?? 200,
          contentType: "application/json",
          body: readFileSync(answer.file),
        });
      }
      return route.fulfill({
        status: answer.status ?? 200,
        contentType: "application/json",
        body: JSON.stringify(answer.json ?? {}),
      });
    }
    if (pathname === "/telemetry.json") {
      return route.fulfill({ status: 404, body: "" });
    }
    return route.continue();
  });
}

export type { Content, Role };
