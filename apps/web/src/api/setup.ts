import { API_BASE, readJson, withCsrf } from "@/api/http";
import {
  normalizeAuthResponse,
  type AuthResponsePayload,
} from "@/api/authResponse";
import type { SetupStatus } from "@/types/auth";

/** First-run instance setup: the status, and the two ways to make the admin. */

interface SetupOAuthStartResponse {
  authorization_url: string;
}

export async function getSetupStatus(): Promise<SetupStatus> {
  const response = await fetch(`${API_BASE}/authentication/setup/status`, {
    credentials: "same-origin",
  });

  if (!response.ok) {
    throw new Error("Failed to load setup status");
  }

  return response.json() as Promise<SetupStatus>;
}

export async function setupBasic(
  adminCode: string,
  username: string,
  email: string,
  password: string,
  /** Spec 039 FR-041: the operator statement version the person acknowledged. */
  operatorVersionId: string,
): Promise<string> {
  const response = await fetch(`${API_BASE}/authentication/setup/basic`, {
    method: "POST",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
    body: JSON.stringify({
      admin_code: adminCode,
      username,
      email,
      password,
      operator_acknowledgement: { terms_version_id: operatorVersionId },
    }),
  });

  const payload = normalizeAuthResponse(
    await readJson<AuthResponsePayload>(response),
  );
  if (!response.ok) {
    throw new Error(payload.message);
  }

  return payload.message;
}

export async function startSetupOAuth(
  providerKey: string,
  adminCode: string,
  /**
   * Spec 039 FR-041: the operator statement version acknowledged. Carried
   * through the provider round trip on the server and recorded at the
   * callback, so the OAuth path cannot make an administrator the local path
   * would refuse.
   */
  operatorVersionId: string,
  username?: string,
): Promise<void> {
  const redirectUri = `${window.location.origin}${API_BASE}/authentication/setup/oauth/${providerKey}/callback`;
  const returnTo = `${window.location.origin}/setup/callback?oauth=success`;

  const response = await fetch(
    `${API_BASE}/authentication/setup/oauth/${providerKey}/start`,
    {
      method: "POST",
      credentials: "same-origin",
      headers: {
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        admin_code: adminCode,
        redirect_uri: redirectUri,
        username: username?.trim() ? username.trim() : undefined,
        return_to: returnTo,
        operator_acknowledgement: { terms_version_id: operatorVersionId },
      }),
    },
  );

  if (!response.ok) {
    const payload = normalizeAuthResponse(
      await readJson<AuthResponsePayload>(response),
    );
    throw new Error(payload.message);
  }

  const payload = await readJson<SetupOAuthStartResponse>(response);
  if (!payload) {
    throw new Error("OAuth start response was not valid JSON");
  }

  window.location.assign(payload.authorization_url);
}
