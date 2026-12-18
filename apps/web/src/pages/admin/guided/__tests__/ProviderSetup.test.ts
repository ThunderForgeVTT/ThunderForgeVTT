import { describe, expect, it } from "vitest";
import type { OAuthProviderConfig } from "@/types/admin";
import { draftOf, providerInput, providerReview } from "../ProviderSetup";

const KEYCLOAK: OAuthProviderConfig = {
  id: "p1",
  providerKey: "keycloak",
  displayName: "Work SSO",
  authorizationUrl: "",
  tokenUrl: "",
  userinfoUrl: null,
  issuerUrl: null,
  requiresIssuerUrl: true,
  scopes: ["openid"],
  oauthClientId: null,
  configured: false,
  enabled: false,
  hasClientSecret: true,
  updatedAt: "",
  configSource: "ADMIN",
} as OAuthProviderConfig;

describe("the sign-in provider setup (spec 115 T040)", () => {
  it("sends the issuer, not a userinfo URL, for an issuer-derived provider", () => {
    const draft = {
      ...draftOf(KEYCLOAK),
      clientId: "vtt",
      issuerUrl: "https://id.example/realms/main",
    };
    const input = providerInput(KEYCLOAK, draft);
    expect(input.issuerUrl).toBe("https://id.example/realms/main");
    expect(input).not.toHaveProperty("userinfoUrl");
    expect(input.oauthClientSecret).toBeUndefined();
  });

  it("reviews a typed secret only as replaced", () => {
    const draft = { ...draftOf(KEYCLOAK), clientSecret: "s3cret" };
    const lines = providerReview(KEYCLOAK, draft);
    expect(lines).toContainEqual({
      label: "Client secret",
      before: "Set",
      after: "Will be replaced",
    });
    expect(JSON.stringify(lines)).not.toContain("s3cret");
    expect(lines).toContainEqual({
      label: "On the sign-in page",
      before: "Hidden",
      after: "Shown",
    });
  });
});
