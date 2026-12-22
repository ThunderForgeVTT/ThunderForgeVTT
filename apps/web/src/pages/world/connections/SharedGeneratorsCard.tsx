import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import type { WorldConnectionShare } from "@/api/connectionSharing";
import { generatorStateWords } from "@/components/images/generatorChoice";
import { useWorldConnectionShares } from "@/hooks/useWorldConnectionShares";

/**
 * Spec 125 (contracts/ui.md, "World Connections page"): the generators
 * members share with this world, each with its sharer, model, how it
 * stands for the reader, its rules in words and what the reader has left
 * today. Every member sees it.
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

export function SharedGeneratorsCard({ worldId }: { worldId: string }) {
  const { sharing, error, refetch } = useWorldConnectionShares(worldId);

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
  if (sharing.shares.length === 0) {
    return (
      <p
        className="text-sm text-muted-foreground"
        data-testid="world-shares-none"
      >
        {sharing.allowed
          ? "Nobody shares a generator with this world yet. Share yours from your Connections page."
          : "Sharing generators is switched off for this world."}
      </p>
    );
  }
  return (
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
              {share.mine ? "Shared by you" : `Shared by ${share.sharerName}`} ·{" "}
              {rulesForMember(share)}
            </p>
          </Card>
        </li>
      ))}
    </ul>
  );
}

export default SharedGeneratorsCard;
