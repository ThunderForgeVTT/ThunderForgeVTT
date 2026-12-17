import { useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import {
  applyLoreLinkProposals,
  getLoreLinkProposals,
  type LoreLinkProposalGroupRecord,
  type LoreProposalDecision,
} from "@/api/loreLinking";

/** The sentence with the proposed words marked, as plain text parts. */
export function markWords(
  sentence: string,
  words: string,
): { before: string; words: string; after: string } {
  const at = sentence.toLowerCase().indexOf(words.toLowerCase());
  if (at < 0) return { before: sentence, words: "", after: "" };
  return {
    before: sentence.slice(0, at),
    words: sentence.slice(at, at + words.length),
    after: sentence.slice(at + words.length),
  };
}

/** One decision per group: the chosen targets accepted or rejected. */
export function decisionFor(
  group: LoreLinkProposalGroupRecord,
  accept: string[],
  reject: string[],
): LoreProposalDecision {
  return {
    sourceEntryId: group.sourceEntry.id,
    expectedRevisionId: group.expectedRevisionId,
    acceptTargetIds: accept,
    rejectTargetIds: reject,
  };
}

/**
 * Spec 113 US2 (FR-008 to FR-010): every link the world's text would gain,
 * for whoever runs the world to accept or reject one at a time, an entry at
 * a time, or all at once. An entry saved since is left alone and said so.
 */
export function LoreLinkProposals({ worldId }: { worldId: string }) {
  const [groups, setGroups] = useState<LoreLinkProposalGroupRecord[] | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = async () => {
    setBusy(true);
    setError(null);
    try {
      setGroups(await getLoreLinkProposals(worldId));
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not find proposals.");
    } finally {
      setBusy(false);
    }
  };

  const apply = async (decisions: LoreProposalDecision[]) => {
    setBusy(true);
    setError(null);
    try {
      const results = await applyLoreLinkProposals(worldId, decisions);
      const linked = results.reduce((n, r) => n + r.linked, 0);
      const changed = results.filter(
        (r) => r.outcome === "CHANGED_SINCE",
      ).length;
      setNote(
        [
          linked > 0
            ? `Linked ${linked} ${linked === 1 ? "name" : "names"}.`
            : null,
          changed > 0
            ? `${changed} ${changed === 1 ? "entry was" : "entries were"} changed since; look again.`
            : null,
        ]
          .filter(Boolean)
          .join(" ") || "Done.",
      );
      setGroups(await getLoreLinkProposals(worldId));
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not apply that.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card className="grid gap-3 p-4" data-testid="lore-link-proposals">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 className="font-semibold">Link the whole world</h3>
          <p className="text-sm text-muted-foreground">
            Find every name your lore mentions without linking, and choose which
            to link.
          </p>
        </div>
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => void load()}
          data-testid="lore-link-proposals-find"
        >
          {groups === null ? "Find links" : "Look again"}
        </Button>
      </div>
      {note ? (
        <p role="status" className="text-sm">
          {note}
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      {groups !== null && groups.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          Nothing to link: every name is linked, or there is nothing yet to link
          to.
        </p>
      ) : null}
      {groups && groups.length > 0 ? (
        <>
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              disabled={busy}
              onClick={() =>
                void apply(
                  groups.map((g) =>
                    decisionFor(
                      g,
                      g.proposals.map((p) => p.target.id),
                      [],
                    ),
                  ),
                )
              }
            >
              Accept all
            </Button>
          </div>
          <ul className="grid gap-4">
            {groups.map((group) => (
              <li
                key={group.sourceEntry.id}
                className="grid gap-2 rounded-lg border p-3"
                data-testid="lore-link-proposal-group"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <Link
                    to={`/world/${worldId}/lore/${group.sourceEntry.id}/view`}
                    className="font-medium text-primary hover:underline"
                  >
                    {group.sourceEntry.title}
                  </Link>
                  <div className="flex gap-2">
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={busy}
                      onClick={() =>
                        void apply([
                          decisionFor(
                            group,
                            group.proposals.map((p) => p.target.id),
                            [],
                          ),
                        ])
                      }
                    >
                      Accept these
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy}
                      onClick={() =>
                        void apply([
                          decisionFor(
                            group,
                            [],
                            group.proposals.map((p) => p.target.id),
                          ),
                        ])
                      }
                    >
                      Reject these
                    </Button>
                  </div>
                </div>
                <ul className="grid gap-2">
                  {group.proposals.map((p) => {
                    const marked = markWords(p.sentence, p.words);
                    return (
                      <li
                        key={p.target.id}
                        className="grid gap-1 text-sm sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center"
                        data-testid="lore-link-proposal"
                      >
                        <p>
                          <span className="text-muted-foreground">
                            “{marked.before}
                          </span>
                          <mark className="rounded bg-primary/15 px-0.5 text-foreground">
                            {marked.words}
                          </mark>
                          <span className="text-muted-foreground">
                            {marked.after}”
                          </span>{" "}
                          → {p.target.title}
                        </p>
                        <div className="flex gap-2">
                          <Button
                            size="sm"
                            variant="secondary"
                            disabled={busy}
                            aria-label={`Link ${p.words} in ${group.sourceEntry.title}`}
                            onClick={() =>
                              void apply([
                                decisionFor(group, [p.target.id], []),
                              ])
                            }
                          >
                            Link
                          </Button>
                          <Button
                            size="sm"
                            variant="ghost"
                            disabled={busy}
                            aria-label={`Don't link ${p.words} in ${group.sourceEntry.title}`}
                            onClick={() =>
                              void apply([
                                decisionFor(group, [], [p.target.id]),
                              ])
                            }
                          >
                            Don&apos;t link
                          </Button>
                        </div>
                      </li>
                    );
                  })}
                </ul>
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </Card>
  );
}
