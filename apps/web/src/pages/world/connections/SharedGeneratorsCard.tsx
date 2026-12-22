import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useState } from "react";
import {
  setWorldConnectionSharing,
  stopWorldConnectionShare,
  type WorldConnectionShare,
} from "@/api/connectionSharing";
import { generatorStateWords } from "@/components/images/generatorChoice";
import { useWorldConnectionShares } from "@/hooks/useWorldConnectionShares";

/**
 * Spec 125 (contracts/ui.md, "World Connections page"): the generators
 * members share with this world, each with its sharer, model, how it
 * stands for the reader, its rules in words and what the reader has left
 * today. Every member sees it.
 *
 * Spec 125 US5 (FR-030): a Game Master also sees the switch that lets
 * members share with the world (on by default; off ends every share and
 * tells each sharer), and a Stop on each share.
 */
function rulesForMember(share: WorldConnectionShare): string {
  const { rules } = share;
  return [
    rules.runMode === "AT_ONCE"
      ? "Runs at once"
      : `${share.sharerName} approves each request`,
    rules.targets === "OWN_CHARACTERS"
      ? "your own characters' portraits and tokens"
      : "anything you may change in the world",
    rules.dailyCap === null
      ? "no daily limit"
      : `${share.remainingToday ?? 0} of ${rules.dailyCap} left today`,
  ].join(" · ");
}

export function SharedGeneratorsCard({
  worldId,
  isGm = false,
}: {
  worldId: string;
  isGm?: boolean;
}) {
  const { sharing, error, refetch } = useWorldConnectionShares(worldId);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);

  const act = async (action: () => Promise<unknown>) => {
    setRefusal(null);
    setBusy(true);
    try {
      await action();
      setConfirming(null);
      await refetch();
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (error) {
    return (
      <div className="flex flex-wrap items-center gap-3">
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
        <Button
          variant="secondary"
          className="min-h-11"
          onClick={() => void refetch()}
        >
          Retry
        </Button>
      </div>
    );
  }
  if (!sharing) return <Loader label="Loading shared generators" />;
  const gmSwitch = isGm ? (
    <label className="flex min-h-11 items-center gap-2 text-sm">
      <input
        type="checkbox"
        data-testid="world-connection-sharing-switch"
        checked={sharing.allowed}
        disabled={busy}
        onChange={(e) => {
          const allowed = e.target.checked;
          void act(() => setWorldConnectionSharing(worldId, allowed));
        }}
      />
      Members may share their generators with this world
    </label>
  ) : null;
  const alert = refusal ? (
    <p role="alert" className="text-sm text-destructive">
      {refusal}
    </p>
  ) : null;
  if (sharing.shares.length === 0) {
    return (
      <div className="grid gap-3">
        {gmSwitch}
        {alert}
        <p
          className="text-sm text-muted-foreground"
          data-testid="world-shares-none"
        >
          {sharing.allowed
            ? "Nobody shares a generator with this world yet. Share yours from your Connections page."
            : "Sharing generators is switched off for this world."}
        </p>
      </div>
    );
  }
  return (
    <div className="grid gap-3">
      {gmSwitch}
      {alert}
      <ul className="grid gap-3">
        {sharing.shares.map((share) => (
          <li key={share.id}>
            <Card
              surface="stone"
              className="grid min-w-0 gap-1 p-4 sm:p-6"
              data-testid={`world-share-${share.id}`}
              data-state={share.state}
            >
              <h4 className="text-base font-semibold [overflow-wrap:anywhere]">
                {share.mine
                  ? "Your generator"
                  : `${share.sharerName}'s generator`}
                {share.modelLabel ? ` · ${share.modelLabel}` : ""}
              </h4>
              <p className="text-sm">
                {generatorStateWords({
                  shareId: share.id,
                  label: share.sharerName,
                  state: share.state,
                  remainingToday: share.remainingToday,
                  resetsAt: share.resetsAt,
                })}
              </p>
              <p className="text-sm text-muted-foreground">
                {share.mine ? "Shared by you" : `Shared by ${share.sharerName}`}{" "}
                · {rulesForMember(share)}
              </p>
              {isGm ? (
                confirming === share.id ? (
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="text-sm">
                      Stop this share? {share.sharerName} is told.
                    </span>
                    <Button
                      variant="danger"
                      className="min-h-11"
                      disabled={busy}
                      data-testid={`world-share-stop-confirm-${share.id}`}
                      onClick={() =>
                        void act(() => stopWorldConnectionShare(share.id))
                      }
                    >
                      Stop
                    </Button>
                    <Button
                      variant="secondary"
                      className="min-h-11"
                      disabled={busy}
                      onClick={() => setConfirming(null)}
                    >
                      Keep
                    </Button>
                  </div>
                ) : (
                  <div>
                    <Button
                      variant="secondary"
                      className="min-h-11"
                      disabled={busy}
                      data-testid={`world-share-stop-${share.id}`}
                      onClick={() => setConfirming(share.id)}
                    >
                      Stop this share
                    </Button>
                  </div>
                )
              ) : null}
            </Card>
          </li>
        ))}
      </ul>
    </div>
  );
}

export default SharedGeneratorsCard;
