/**
 * The plumbing every REST call shares: the API base, the CSRF header and a
 * JSON read that tolerates a body that is not JSON.
 *
 * It lives apart from `auth.ts` so that the GraphQL client and every other
 * API module depend on the transport, not on the sign-in endpoints.
 */

export const API_BASE = "/api";

function readCookie(name: string): string | null {
  if (typeof document === "undefined") {
    return null;
  }

  const prefix = `${name}=`;
  return (
    document.cookie
      .split(";")
      .map((part) => part.trim())
      .find((part) => part.startsWith(prefix))
      ?.slice(prefix.length) ?? null
  );
}

export function withCsrf(headers: HeadersInit = {}): HeadersInit {
  const csrfToken = readCookie("csrf_token");
  if (!csrfToken) {
    return headers;
  }

  return {
    ...headers,
    "x-csrf-token": csrfToken,
  };
}

export async function readJson<T>(response: Response): Promise<T | null> {
  const contentType = response.headers.get("content-type") ?? "";
  if (!contentType.includes("application/json")) {
    return null;
  }

  return (await response.json()) as T;
}
