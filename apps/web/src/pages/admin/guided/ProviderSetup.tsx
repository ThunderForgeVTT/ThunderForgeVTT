import { useRef, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { testOAuthProvider, type ProviderTestResult } from "@/api/admin";
import type {
  OAuthProviderConfig,
  UpdateOAuthProviderInput,
} from "@/types/admin";
import { SignInButtonPreview } from "../effects/Previews";
import { saveOAuthProvider, useAdminPageData } from "../useAdminPageData";

/**
 * Spec 115 T040: a sign-in provider, one question at a time, then a test, a
 * review and one Apply through the existing whole-provider save, which is
 * already all-or-none. Nothing is saved before Apply. A provider the
 * environment configured is not offered: only its switch is the operator's,
 * and that is in the providers table.
 */

export interface ProviderDraft {
  displayName: string;
  clientId: string;
  clientSecret: string;
  issuerUrl: string;
  userinfoUrl: string;
  scopes: string;
  enabled: boolean;
}

const STEPS = ["choose", "name", "credentials", "where", "test", "review"];

export function draftOf(provider: OAuthProviderConfig): ProviderDraft {
  return {
    displayName: provider.displayName,
    clientId: provider.oauthClientId ?? "",
    clientSecret: "",
    issuerUrl: provider.issuerUrl ?? "",
    userinfoUrl: provider.userinfoUrl ?? "",
    scopes: provider.scopes.join(" "),
    enabled: true,
  };
}

/** What the save and the test send: the form's own rule (OAuthProviderForm). */
export function providerInput(
  provider: OAuthProviderConfig,
  draft: ProviderDraft,
): UpdateOAuthProviderInput {
  return {
    displayName: draft.displayName.trim(),
    oauthClientId: draft.clientId.trim() || undefined,
    oauthClientSecret: draft.clientSecret.trim() || undefined,
    enabled: draft.enabled,
    ...(provider.requiresIssuerUrl
      ? { issuerUrl: draft.issuerUrl.trim() || undefined }
      : { userinfoUrl: draft.userinfoUrl.trim() || undefined }),
    scopes: draft.scopes
      .split(/\s+/)
      .map((item) => item.trim())
      .filter(Boolean),
  };
}

/** Old to new, for the review. The secret only as "will be replaced". */
export function providerReview(
  provider: OAuthProviderConfig,
  draft: ProviderDraft,
): { label: string; before: string; after: string }[] {
  const shown = (v: string | null | undefined) => (v ? v : "Not set");
  const lines: { label: string; before: string; after: string }[] = [];
  const add = (label: string, before: string, after: string) => {
    if (before !== after) lines.push({ label, before, after });
  };
  add("Name", provider.displayName, draft.displayName.trim());
  add("Client id", shown(provider.oauthClientId), shown(draft.clientId.trim()));
  if (draft.clientSecret.trim()) {
    lines.push({
      label: "Client secret",
      before: provider.hasClientSecret ? "Set" : "Not set",
      after: "Will be replaced",
    });
  }
  if (provider.requiresIssuerUrl) {
    add("Issuer URL", shown(provider.issuerUrl), shown(draft.issuerUrl.trim()));
  } else {
    add(
      "Userinfo URL",
      shown(provider.userinfoUrl),
      shown(draft.userinfoUrl.trim()),
    );
  }
  add("Scopes", provider.scopes.join(" "), draft.scopes.trim());
  add(
    "On the sign-in page",
    provider.enabled ? "Shown" : "Hidden",
    draft.enabled ? "Shown" : "Hidden",
  );
  return lines;
}

export function ProviderSetup({ onClose }: { onClose: () => void }) {
  const { data, error } = useAdminPageData();
  if (!data) {
    return error ? (
      <StatusBadge variant="danger">{error}</StatusBadge>
    ) : (
      <Loader label="Loading sign-in providers" />
    );
  }
  const providers = data.oauthProviders.filter(
    (provider) => provider.configSource !== "ENV",
  );
  return <ProviderFlow providers={providers} onClose={onClose} />;
}

function ProviderFlow({
  providers,
  onClose,
}: {
  providers: OAuthProviderConfig[];
  onClose: () => void;
}) {
  const [step, setStep] = useState(0);
  const [providerId, setProviderId] = useState("");
  const [draft, setDraft] = useState<ProviderDraft | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [test, setTest] = useState<ProviderTestResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);

  const provider = providers.find((p) => p.id === providerId) ?? null;
  const set = (patch: Partial<ProviderDraft>) =>
    setDraft((current) => (current ? { ...current, ...patch } : current));

  const go = (next: number) => {
    setProblem(null);
    setStep(next);
    requestAnimationFrame(() => headingRef.current?.focus());
  };

  const next = () => {
    if (step === 0 && !provider) {
      setProblem("Choose the provider to set up.");
      return;
    }
    if (step === 1 && draft && draft.displayName.trim() === "") {
      setProblem("Give it the name people will see on its button.");
      return;
    }
    if (step === 2 && draft && draft.clientId.trim() === "") {
      setProblem("Give the client id the provider issued for this instance.");
      return;
    }
    if (
      step === 3 &&
      provider?.requiresIssuerUrl &&
      draft?.issuerUrl.trim() === ""
    ) {
      setProblem("Give the provider's issuer URL.");
      return;
    }
    go(step + 1);
  };

  const runTest = async () => {
    if (!provider || !draft) return;
    setBusy(true);
    setTest(null);
    try {
      setTest(
        await testOAuthProvider(provider.id, providerInput(provider, draft)),
      );
    } catch (cause) {
      setTest({
        reachable: false,
        reason: cause instanceof Error ? cause.message : "The test failed.",
      });
    } finally {
      setBusy(false);
    }
  };

  const apply = async () => {
    if (!provider || !draft) return;
    setBusy(true);
    setProblem(null);
    try {
      const saved = await saveOAuthProvider(
        provider.id,
        providerInput(provider, draft),
      );
      setDone(
        saved.enabled
          ? `${saved.displayName} is set up, and its button is on the sign-in page.`
          : `${saved.displayName} is set up. Its button stays off the sign-in page until you show it.`,
      );
    } catch (cause) {
      // The save is all-or-none: nothing was written. The reason is the
      // server's, and it names what to change.
      setProblem(
        cause instanceof Error ? cause.message : "The provider was not saved.",
      );
    } finally {
      setBusy(false);
    }
  };

  const titles = [
    "Which provider",
    "Its name on the sign-in page",
    "The credentials",
    "Where it is",
    "Try it",
    "Review and apply",
  ];

  return (
    <Card
      surface="parchment"
      className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-4 p-6"
      data-testid="guided-setup-provider"
      data-stage={done ? "done" : STEPS[step]}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <p className="text-sm text-muted-foreground">
          Set up a sign-in provider
          {done ? null : ` · step ${step + 1} of ${STEPS.length}`}
        </p>
        {done ? null : (
          <Button
            variant="ghost"
            size="sm"
            onClick={onClose}
            data-testid="guided-leave"
          >
            Leave without saving
          </Button>
        )}
      </div>
      <h3
        ref={headingRef}
        tabIndex={-1}
        className="text-lg font-semibold outline-none"
        data-testid="guided-step-title"
      >
        {done ? "Done" : titles[step]}
      </h3>

      {done ? (
        <div
          className="grid gap-3"
          data-testid="guided-done"
          aria-live="polite"
        >
          <p>{done}</p>
          <div>
            <Button size="sm" onClick={onClose} data-testid="guided-close">
              Close
            </Button>
          </div>
        </div>
      ) : (
        <>
          {step === 0 ? (
            <label className="grid gap-1 text-sm">
              <span className="text-muted-foreground">
                The providers this instance knows. One the environment set up is
                not offered here: only its switch is yours.
              </span>
              <select
                className="flex h-10 w-full rounded-lg border border-input bg-transparent px-2.5 py-2 text-base outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
                value={providerId}
                data-testid="provider-setup-choose"
                onChange={(event) => {
                  setProviderId(event.target.value);
                  const chosen = providers.find(
                    (p) => p.id === event.target.value,
                  );
                  setDraft(chosen ? draftOf(chosen) : null);
                  setTest(null);
                }}
              >
                <option value="">Choose a provider…</option>
                {providers.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.displayName}
                  </option>
                ))}
              </select>
            </label>
          ) : null}

          {step === 1 && draft ? (
            <div className="grid gap-3">
              <Field
                label="Name"
                htmlFor="provider-setup-name"
                hint="What its button says on the sign-in page."
              >
                <Input
                  id="provider-setup-name"
                  data-testid="provider-setup-name"
                  value={draft.displayName}
                  onChange={(event) => set({ displayName: event.target.value })}
                />
              </Field>
              <SignInButtonPreview name={draft.displayName} />
            </div>
          ) : null}

          {step === 2 && draft && provider ? (
            <div className="grid gap-3">
              <p className="max-w-[70ch] text-muted-foreground">
                The client id and secret the provider issued when you registered
                this instance with it.
              </p>
              <Field label="Client id" htmlFor="provider-setup-client-id">
                <Input
                  id="provider-setup-client-id"
                  data-testid="provider-setup-client-id"
                  value={draft.clientId}
                  onChange={(event) => set({ clientId: event.target.value })}
                />
              </Field>
              <Field
                label="Client secret"
                htmlFor="provider-setup-client-secret"
                hint={
                  provider.hasClientSecret
                    ? "Leave blank to keep the stored secret."
                    : "Stored encrypted, and never shown again."
                }
              >
                <Input
                  id="provider-setup-client-secret"
                  data-testid="provider-setup-client-secret"
                  type="password"
                  autoComplete="new-password"
                  value={draft.clientSecret}
                  onChange={(event) =>
                    set({ clientSecret: event.target.value })
                  }
                />
              </Field>
            </div>
          ) : null}

          {step === 3 && draft && provider ? (
            <div className="grid gap-3">
              {provider.requiresIssuerUrl ? (
                <Field
                  label="Issuer URL"
                  htmlFor="provider-setup-issuer"
                  hint="The provider's base URL; its sign-in, token and user endpoints are worked out from it."
                >
                  <Input
                    id="provider-setup-issuer"
                    data-testid="provider-setup-issuer"
                    placeholder="https://id.example.com/realms/main"
                    value={draft.issuerUrl}
                    onChange={(event) => set({ issuerUrl: event.target.value })}
                  />
                </Field>
              ) : (
                <Field
                  label="Userinfo URL"
                  htmlFor="provider-setup-userinfo"
                  hint="Where this instance asks who signed in. Leave it as it is unless the provider says otherwise."
                >
                  <Input
                    id="provider-setup-userinfo"
                    data-testid="provider-setup-userinfo"
                    value={draft.userinfoUrl}
                    onChange={(event) =>
                      set({ userinfoUrl: event.target.value })
                    }
                  />
                </Field>
              )}
              <Field
                label="Scopes"
                htmlFor="provider-setup-scopes"
                hint="What this instance asks the provider for, separated by spaces."
              >
                <Input
                  id="provider-setup-scopes"
                  data-testid="provider-setup-scopes"
                  value={draft.scopes}
                  onChange={(event) => set({ scopes: event.target.value })}
                />
              </Field>
            </div>
          ) : null}

          {step === 4 ? (
            <div className="grid gap-3">
              <p className="max-w-[70ch] text-muted-foreground">
                Ask the provider whether it is where you said, before anything
                is saved. No secret is sent.
              </p>
              <div>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void runTest()}
                  disabled={busy}
                  data-testid="guided-test-run"
                >
                  {busy ? "Testing…" : "Test it"}
                </Button>
              </div>
              {test ? (
                <p
                  role="status"
                  data-testid="guided-test-result"
                  data-ok={test.reachable ? "true" : "false"}
                  className={
                    test.reachable ? "text-sm" : "text-sm text-destructive"
                  }
                >
                  {test.reachable ? "The provider answered." : test.reason}
                </p>
              ) : null}
              <p className="text-sm text-muted-foreground">
                Testing is optional. You can go on to the review without it.
              </p>
            </div>
          ) : null}

          {step === 5 && draft && provider ? (
            <div className="grid gap-3">
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  className="size-4"
                  checked={draft.enabled}
                  data-testid="provider-setup-enabled"
                  onChange={(event) => set({ enabled: event.target.checked })}
                />
                Show its button on the sign-in page
              </label>
              <ul className="grid gap-2" data-testid="guided-review">
                {providerReview(provider, draft).map((line) => (
                  <li
                    key={line.label}
                    className="grid gap-0.5 rounded-lg border border-border p-3 text-sm"
                  >
                    <span className="font-medium">{line.label}</span>
                    <span className="[overflow-wrap:anywhere] text-muted-foreground">
                      {line.before} → {line.after}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          {problem ? (
            <StatusBadge variant="danger" data-testid="guided-problem">
              {problem}
            </StatusBadge>
          ) : null}

          <div className="flex flex-wrap gap-2">
            {step > 0 ? (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => go(step - 1)}
                disabled={busy}
                data-testid="guided-back"
              >
                Back
              </Button>
            ) : null}
            {step === STEPS.length - 1 ? (
              <Button
                size="sm"
                onClick={() => void apply()}
                disabled={
                  busy ||
                  !provider ||
                  !draft ||
                  providerReview(provider, draft).length === 0
                }
                data-testid="guided-apply"
              >
                {busy ? "Applying…" : "Apply"}
              </Button>
            ) : (
              <Button size="sm" onClick={next} data-testid="guided-next">
                Next
              </Button>
            )}
          </div>
        </>
      )}
    </Card>
  );
}
