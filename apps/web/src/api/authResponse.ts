import type { AuthSessionResponse, AuthUser } from "@/types/auth";

/** The server's session payload, as sign-in and setup both return it. */
export interface AuthResponsePayload {
  status?: string;
  message?: string;
  login_two_factor_challenge_id?: string | null;
  requires_email_verification?: boolean;
  session?: {
    authenticated: boolean;
    session_expires_at: string;
    user: AuthUser;
    account_disabled?: boolean;
  } | null;
}

export function normalizeAuthResponse(
  payload: AuthResponsePayload | null,
): AuthSessionResponse {
  return {
    status: payload?.status ?? "unknown",
    message: payload?.message ?? "Request completed",
    loginTwoFactorChallengeId: payload?.login_two_factor_challenge_id ?? null,
    requiresEmailVerification: payload?.requires_email_verification ?? false,
    session: payload?.session
      ? {
          authenticated: payload.session.authenticated,
          sessionExpiresAt: payload.session.session_expires_at,
          accountDisabled: payload.session.account_disabled ?? false,
          user: {
            ...payload.session.user,
            role:
              payload.session.user.role ??
              (payload.session.user.is_admin ? "admin" : "user"),
          },
        }
      : null,
  };
}
