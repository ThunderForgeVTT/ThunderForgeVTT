import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import {
  copySharedItemToWorld,
  getMyDmWorlds,
  getSharedItem,
} from "@/api/itemShares";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { useAuth } from "@/hooks/useAuth";
import type { DmWorldSummary, SharedItemPreview } from "@/types/itemShare";
import { effectTypeLabel } from "@/utils/effectLabels";

/**
 * Spec 013 (T049, User Story 5): `/shared/item/:code` — a read-only preview of a shared item, with a
 * "Copy to World" deep-clone flow.
 *
 * # This page renders for a signed-out visitor
 *
 * ADR-071. It used to redirect to `/login` before fetching anything, and its
 * route used to be wrapped in `RequireAuthenticated`; both are gone. A resolver
 * that answers anonymously behind a route that redirects to login is the same
 * wall in a different place, so restoring either would undo the decision
 * without touching the server.
 *
 * The preview loads first, for anybody, from `/api/graphql/public`.
 * Authentication is asked for at exactly one point — pressing "Copy to World" —
 * because viewing and copying are different acts with different requirements.
 *
 * World membership is not required either, and never was: that is what a share
 * link is for. The preview shows nothing identifying the source world or its
 * members.
 */
export default function SharedItemPage() {
  const { code = "" } = useParams();
  const navigate = useNavigate();
  const { isAuthenticated, isLoading: authLoading } = useAuth();
  const [preview, setPreview] = useState<SharedItemPreview | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [dmWorlds, setDmWorlds] = useState<DmWorldSummary[] | null>(null);
  const [selectedWorldId, setSelectedWorldId] = useState("");
  const [step, setStep] = useState<"idle" | "confirming" | "copying" | "done">(
    "idle",
  );
  const [copyError, setCopyError] = useState<string | null>(null);
  const [copiedWorldName, setCopiedWorldName] = useState<string | null>(null);

  // No auth gate around this. A visitor with no account sees the item.
  useEffect(() => {
    if (!code) {
      return;
    }
    let active = true;

    getSharedItem(code)
      .then((previewResult) => {
        if (active) {
          setPreview(previewResult);
        }
      })
      .catch((err) => {
        if (active) {
          // Revoked, moderated, deleted and never-existed all land here with
          // one identical sentence, deliberately (ADR-071). It is shown
          // verbatim rather than replaced, because replacing it with our own
          // wording is how the cases start reading differently.
          setLoadError(
            err instanceof Error
              ? err.message
              : "This share link is no longer available.",
          );
        }
      })
      .finally(() => {
        if (active) {
          setIsLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [code]);

  // The destination worlds are only needed once somebody wants to copy, and
  // only exist for a signed-in caller.
  useEffect(() => {
    if (step !== "confirming" || !isAuthenticated) {
      return;
    }
    let active = true;
    getMyDmWorlds()
      .then((worlds) => {
        if (active) {
          setDmWorlds(worlds);
        }
      })
      .catch((err: unknown) => {
        if (active) {
          setCopyError(
            err instanceof Error ? err.message : "Could not load your worlds.",
          );
        }
      });
    return () => {
      active = false;
    };
  }, [step, isAuthenticated]);

  // The sign-in point, and the only one. `returnTo` brings them back here
  // rather than to a dashboard, so the link they followed still resolves to
  // what they were looking at.
  const handleCopyPressed = () => {
    if (!isAuthenticated) {
      navigate(`/login?returnTo=${encodeURIComponent(`/shared/item/${code}`)}`);
      return;
    }
    setStep("confirming");
  };

  if (authLoading || isLoading) {
    return <Loader fullScreen label="Loading shared item" />;
  }

  const handleConfirmCopy = async () => {
    if (!selectedWorldId) {
      return;
    }
    setStep("copying");
    setCopyError(null);
    try {
      const created = await copySharedItemToWorld(code, selectedWorldId);
      setCopiedWorldName(
        dmWorlds?.find((w) => w.id === created.worldId)?.name ?? "your world",
      );
      setStep("done");
    } catch (err) {
      setCopyError(err instanceof Error ? err.message : "Failed to copy item");
      setStep("confirming");
    }
  };

  return (
    <>
      <SEO
        title="Shared item"
        description="A shared item from ThunderForge"
        noindex
      />
      <Container>
        <main className="grid min-h-[60vh] place-items-center py-16">
          {loadError || !preview ? (
            <Card className="grid w-full max-w-lg gap-4 p-6 text-center">
              <StatusBadge variant="danger">
                {loadError ?? "This share link is no longer available."}
              </StatusBadge>
              <Button onClick={() => navigate("/welcome")}>Return home</Button>
            </Card>
          ) : step === "done" ? (
            <Card className="grid w-full max-w-lg gap-4 p-6 text-center">
              <h1 className="text-2xl font-semibold">Copied!</h1>
              <p className="text-muted-foreground">
                {preview.name} was copied to {copiedWorldName}.
              </p>
              <Button onClick={() => navigate("/welcome")}>Return home</Button>
            </Card>
          ) : (
            <Card className="grid w-full max-w-lg gap-4 p-6">
              <div>
                <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
                  Item
                </p>
                <h1 className="text-2xl font-semibold">{preview.name}</h1>
                <p className="text-muted-foreground whitespace-pre-wrap">
                  {preview.description || (
                    <span className="italic">No description.</span>
                  )}
                </p>
                {preview.effects.length > 0 ? (
                  <ul className="mt-2 grid gap-1 text-sm text-muted-foreground">
                    {preview.effects.map((effect) => (
                      <li key={effect.id}>
                        <span className="font-medium text-foreground">
                          {effectTypeLabel(effect.effectType)}
                        </span>{" "}
                        — {effect.formula} → {effect.target}
                      </li>
                    ))}
                  </ul>
                ) : null}
              </div>

              {step === "idle" ? (
                <Button onClick={handleCopyPressed} icon="worlds">
                  Copy to World
                </Button>
              ) : (
                <div className="grid gap-3">
                  {dmWorlds && dmWorlds.length > 0 ? (
                    <>
                      <select
                        value={selectedWorldId}
                        onChange={(e) => setSelectedWorldId(e.target.value)}
                        className="h-9 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
                      >
                        <option value="">Choose a world...</option>
                        {dmWorlds.map((world) => (
                          <option key={world.id} value={world.id}>
                            {world.name}
                          </option>
                        ))}
                      </select>
                      <div className="flex gap-3">
                        <Button
                          onClick={() => void handleConfirmCopy()}
                          disabled={!selectedWorldId || step === "copying"}
                        >
                          {step === "copying" ? "Copying..." : "Confirm copy"}
                        </Button>
                        <Button variant="ghost" onClick={() => setStep("idle")}>
                          Cancel
                        </Button>
                      </div>
                      {copyError ? (
                        <StatusBadge variant="danger">{copyError}</StatusBadge>
                      ) : null}
                    </>
                  ) : (
                    <p className="text-sm text-muted-foreground">
                      You don't have DM-level access to any world yet — create
                      or run a world first to copy this item into it.
                    </p>
                  )}
                </div>
              )}
            </Card>
          )}
        </main>
      </Container>
    </>
  );
}
