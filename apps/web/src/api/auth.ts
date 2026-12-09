import {
  normalizeAuthResponse,
  type AuthResponsePayload,
} from "@/api/authResponse";
import { API_BASE, readJson, withCsrf } from "@/api/http";
import type {
  AuthSessionResponse,
  LoginPayload,
  OAuthActionResponse,
  RegisterPayload,
} from "@/types/auth";

/**
 * Signing in and staying signed in: password, OAuth, two-factor and the
 * session itself. Transport helpers live in `http.ts`, first-run setup in
 * `setup.ts`, and a person's data export and deletion in `userData.ts`.
 */

interface OAuthResponsePayload {
  status?: string;
  message?: string;
  challenge_id?: string | null;
  login_two_factor_challenge_id?: string | null;
}

const OAUTH_RETURN_TO_STORAGE_KEY = "thunderforge.oauth.returnTo";

const SEPARATOR = "~UwU~";

function encodeCredentials(
  username: string,
  password: string,
  id = "",
): string {
  return btoa([id, username, password].join(SEPARATOR));
}

function normalizeOAuthResponse(
  payload: OAuthResponsePayload | null,
): OAuthActionResponse {
  return {
    status: payload?.status ?? "unknown",
    message: payload?.message ?? "Request completed",
    challengeId: payload?.challenge_id ?? null,
    loginTwoFactorChallengeId: payload?.login_two_factor_challenge_id ?? null,
  };
}

async function expectAuthResponse(
  response: Response,
): Promise<AuthSessionResponse> {
  const payload = normalizeAuthResponse(
    await readJson<AuthResponsePayload>(response),
  );

  if (!response.ok) {
    // Spec 041 FR-019. Both of these are a 401 that is not a refusal: one
    // asks for a code, the other asks the person to enrol before the sign-in
    // can finish. Throwing on either would turn a step into an error.
    if (
      payload.status === "two_factor_required" ||
      payload.status === "two_factor_enrolment_required"
    ) {
      return payload;
    }

    const error = new Error(payload.message || "Request failed");
    (error as Error & { response?: AuthSessionResponse }).response = payload;
    throw error;
  }

  return payload;
}

async function expectOAuthResponse(
  response: Response,
): Promise<OAuthActionResponse> {
  const payload = normalizeOAuthResponse(
    await readJson<OAuthResponsePayload>(response),
  );

  if (!response.ok) {
    const error = new Error(payload.message || "Request failed");
    (error as Error & { response?: OAuthActionResponse }).response = payload;
    throw error;
  }

  return payload;
}

export function login(payload: LoginPayload): Promise<AuthSessionResponse> {
  return fetch(`${API_BASE}/authentication/login`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
    body: JSON.stringify(payload),
  }).then(expectAuthResponse);
}

export function register(
  payload: RegisterPayload,
): Promise<AuthSessionResponse> {
  return fetch(`${API_BASE}/authentication/register`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
    body: JSON.stringify(payload),
  }).then(expectAuthResponse);
}

export function logout(): Promise<AuthSessionResponse> {
  return fetch(`${API_BASE}/authentication/logout`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
  }).then(expectAuthResponse);
}

export function refresh(): Promise<AuthSessionResponse> {
  return fetch(`${API_BASE}/authentication/session/refresh`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
  }).then(expectAuthResponse);
}

export function getCurrentSession(): Promise<AuthSessionResponse> {
  return fetch(`${API_BASE}/authentication/session`, {
    credentials: "same-origin",
  }).then(expectAuthResponse);
}

export function startOAuthLogin(
  providerKey: string,
  returnTo = "/welcome",
  options: { invitation?: string } = {},
): void {
  if (typeof window === "undefined") {
    return;
  }

  window.sessionStorage.setItem(OAUTH_RETURN_TO_STORAGE_KEY, returnTo);
  const redirectUri = `${window.location.origin}/oauth/callback/${providerKey}`;
  const absoluteReturnTo = new URL(returnTo, window.location.origin).toString();
  const startUrl = new URL(
    `${API_BASE}/authentication/oauth/${providerKey}/start`,
    window.location.origin,
  );
  startUrl.searchParams.set("redirect_uri", redirectUri);
  startUrl.searchParams.set("return_to", absoluteReturnTo);
  // An invitation rides the authorization session the server creates here, so
  // it survives the round trip to the provider without a cookie of its own.
  if (options.invitation) {
    startUrl.searchParams.set("invitation", options.invitation);
  }
  window.location.assign(startUrl.toString());
}

export function consumeOAuthReturnTo(fallback = "/welcome"): string {
  if (typeof window === "undefined") {
    return fallback;
  }

  const stored = window.sessionStorage.getItem(OAUTH_RETURN_TO_STORAGE_KEY);
  window.sessionStorage.removeItem(OAUTH_RETURN_TO_STORAGE_KEY);
  return stored && stored.startsWith("/") ? stored : fallback;
}

export function exchangeOAuthCode(
  providerKey: string,
  code: string,
  state: string,
): Promise<OAuthActionResponse> {
  return fetch(`${API_BASE}/authentication/oauth/${providerKey}/token`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
    body: JSON.stringify({ code, state }),
  }).then(expectOAuthResponse);
}

export function confirmOAuthLink(
  challengeId: string,
  password: string,
): Promise<OAuthActionResponse> {
  return fetch(`${API_BASE}/authentication/oauth/link/confirm`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
    body: JSON.stringify({
      challenge_id: challengeId,
      password,
    }),
  }).then(expectOAuthResponse);
}

/**
 * Answer a login challenge with an authenticator code **or** a recovery code.
 *
 * Spec 041 FR-007. Exactly one: the server refuses a request carrying both,
 * because a client sending both is asking for two chances counted as one
 * attempt. `undefined` is used rather than an empty string so the field is
 * absent from the JSON entirely — the server distinguishes "not offered" from
 * "offered and blank".
 *
 * Recovery codes were spendable here from the day they were issued, and
 * unreachable: this function took a `code` and the sign-in screen validated it
 * against `/^\d{6}$/`, so somebody who had lost their phone had nowhere to
 * type the credential that exists precisely for that moment.
 */
export function verifyTwoFactor(
  challengeId: string,
  credential: { code?: string; recoveryCode?: string },
): Promise<OAuthActionResponse> {
  return fetch(`${API_BASE}/authentication/2fa/verify`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
    body: JSON.stringify({
      challenge_id: challengeId,
      code: credential.code?.trim() || undefined,
      recovery_code: credential.recoveryCode?.trim() || undefined,
    }),
  }).then(expectOAuthResponse);
}

export function basicLogin(
  username: string,
  password: string,
): Promise<string> {
  return fetch(`${API_BASE}/authentication/basic`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf(),
    body: encodeCredentials(username, password),
  }).then(
    async (response) => normalizeAuthResponse(await readJson(response)).message,
  );
}

export function basicSignUp(
  username: string,
  password: string,
): Promise<string> {
  return basicLogin(username, password);
}
