import { useEffect, useMemo, useState } from "react";
import { postGraphQL } from "@/api/graphqlClient";
import {
  callForSave,
  type SaveActionRecord,
  type SaveVisibility,
} from "@/api/saves";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { useWorldSystemConditions } from "@/hooks/useWorldSystemConditions";
import type { SceneToken } from "@/types/token";
import { reasonText, saveText } from "../AttackLog/saveText";
import { useSelectedTokenIds } from "../useSelectedTokenIds";
import { offerQuestion } from "../OfferPrompt/offerText";

/** The most targets one call may name (the server's limit). */
export const MAX_SAVE_TARGETS = 20;

interface SaveEntry {
  id: string;
  name: string;
  ability: string;
}

/** The world's abilities that declare a save (their `rules.save`). */
function getSaveEntries(worldId: string): Promise<SaveEntry[]> {
  return postGraphQL<{
    worldAbilities: {
      id: string;
      name: string;
      rules: { save?: { ability?: string } } | null;
    }[];
  }>(
    `
      query SaveEntries($worldId: UUID!) {
        worldAbilities(worldId: $worldId) { id name rules }
      }
    `,
    { worldId },
  ).then((data) =>
    data.worldAbilities
      .filter((a) => a.rules?.save?.ability)
      .map((a) => ({
        id: a.id,
        name: a.name,
        ability: a.rules?.save?.ability ?? "",
      })),
  );
}

export interface SaveFlowProps {
  worldId: string;
  sceneId: string;
  /** Every token on the scene, as this viewer was sent them. */
  tokens: SceneToken[];
  /** The creature calling for the save; unset for a Game Master's own. */
  casterTokenId?: string | null;
  isGm: boolean;
  onClose: () => void;
}

function tokenLabel(token: SceneToken): string {
  return token.name?.trim() || "Unnamed creature";
}

/**
 * Call for a saving throw (spec 126 US2): an ability that declares one, or —
 * for a Game Master — a save of their own (a trap), from up to twenty
 * creatures. The server rolls and judges each, and offers each outcome to
 * whoever controls the creature; this shows what came back.
 */
export function SaveFlow({
  worldId,
  sceneId,
  tokens,
  casterTokenId = null,
  isGm,
  onClose,
}: SaveFlowProps) {
  const selected = useSelectedTokenIds();
  const { conditions } = useWorldSystemConditions(worldId);
  const [entries, setEntries] = useState<SaveEntry[]>([]);
  const [entryId, setEntryId] = useState("");
  const [adHoc, setAdHoc] = useState(false);
  const [ability, setAbility] = useState("");
  const [dc, setDc] = useState("13");
  const [onFailCondition, setOnFailCondition] = useState("");
  const [visibility, setVisibility] = useState<SaveVisibility>("EVERYONE");
  // Until the Game Master picks, the targets are the selected tokens other
  // than the caster.
  const [picked, setPicked] = useState<string[] | null>(null);
  const targets = useMemo(
    () => picked ?? selected.filter((id) => id !== casterTokenId),
    [picked, selected, casterTokenId],
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<SaveActionRecord | null>(null);

  useEffect(() => {
    getSaveEntries(worldId)
      .then(setEntries)
      .catch(() => setEntries([]));
  }, [worldId]);

  const candidates = useMemo(
    () => tokens.filter((t) => t.tokenId !== casterTokenId),
    [tokens, casterTokenId],
  );
  const abilities = useMemo(
    () => [...new Set(entries.map((e) => e.ability))].sort(),
    [entries],
  );

  const ready =
    targets.length > 0 &&
    targets.length <= MAX_SAVE_TARGETS &&
    (adHoc ? ability.trim() !== "" && dc.trim() !== "" : entryId !== "");

  const call = async () => {
    setBusy(true);
    setError(null);
    try {
      setResult(
        await callForSave({
          worldId,
          sceneId,
          casterTokenId: adHoc ? null : casterTokenId,
          abilityId: adHoc ? null : entryId,
          adHoc: adHoc
            ? {
                ability: ability.trim(),
                dc: Number.parseInt(dc, 10),
                onFail: {
                  damage: "NONE",
                  conditions: onFailCondition ? [onFailCondition] : [],
                },
                onSuccess: { damage: "NONE", conditions: [] },
              }
            : null,
          targetTokenIds: targets,
          visibility: isGm ? visibility : null,
        }),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : "The save failed");
    } finally {
      setBusy(false);
    }
  };

  const toggle = (tokenId: string) =>
    setPicked(
      targets.includes(tokenId)
        ? targets.filter((id) => id !== tokenId)
        : [...targets, tokenId],
    );

  return (
    <section
      aria-label="Call for a save"
      data-testid="save-flow"
      className="grid gap-2 rounded border border-border p-2 text-sm"
    >
      <h3 className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
        Call for a save
      </h3>
      {isGm ? (
        <label className="flex items-center gap-2 text-xs">
          <input
            type="checkbox"
            checked={adHoc}
            onChange={(e) => setAdHoc(e.target.checked)}
            data-testid="save-flow-ad-hoc"
          />
          A save of my own (no ability behind it)
        </label>
      ) : null}
      {adHoc ? (
        <div className="grid gap-1">
          <label className="grid gap-0.5 text-xs">
            Ability
            <input
              list="save-flow-abilities"
              value={ability}
              onChange={(e) => setAbility(e.target.value)}
              className="rounded border border-border bg-background px-1"
            />
            <datalist id="save-flow-abilities">
              {abilities.map((a) => (
                <option key={a} value={a} />
              ))}
            </datalist>
          </label>
          <label className="grid gap-0.5 text-xs">
            DC
            <input
              type="number"
              value={dc}
              onChange={(e) => setDc(e.target.value)}
              className="w-20 rounded border border-border bg-background px-1"
            />
          </label>
          <label className="grid gap-0.5 text-xs">
            On a failure
            <select
              value={onFailCondition}
              onChange={(e) => setOnFailCondition(e.target.value)}
              className="rounded border border-border bg-background px-1"
            >
              <option value="">No condition</option>
              {conditions.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.label}
                </option>
              ))}
            </select>
          </label>
        </div>
      ) : (
        <label className="grid gap-0.5 text-xs">
          What calls for it
          <select
            value={entryId}
            onChange={(e) => setEntryId(e.target.value)}
            data-testid="save-flow-entry"
            className="rounded border border-border bg-background px-1"
          >
            <option value="">Choose an ability with a save</option>
            {entries.map((e) => (
              <option key={e.id} value={e.id}>
                {e.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <fieldset className="grid gap-0.5">
        <legend className="text-xs">
          Who makes it ({targets.length} of up to {MAX_SAVE_TARGETS})
        </legend>
        {candidates.map((token) => (
          <label
            key={token.tokenId}
            className="flex items-center gap-2 text-xs"
          >
            <input
              type="checkbox"
              checked={targets.includes(token.tokenId)}
              onChange={() => toggle(token.tokenId)}
            />
            {tokenLabel(token)}
          </label>
        ))}
      </fieldset>
      {isGm ? (
        <label className="grid gap-0.5 text-xs">
          Who sees it
          <select
            value={visibility}
            onChange={(e) => setVisibility(e.target.value as SaveVisibility)}
            className="rounded border border-border bg-background px-1"
          >
            <option value="EVERYONE">Everyone</option>
            <option value="GM_EYES">The Game Master and its controller</option>
            <option value="GM_ONLY">The Game Master only</option>
          </select>
        </label>
      ) : null}
      <div className="flex gap-2">
        <Button
          type="button"
          size="sm"
          disabled={!ready || busy}
          onClick={() => void call()}
          data-testid="save-flow-call"
        >
          Call for the save
        </Button>
        <Button type="button" size="sm" variant="secondary" onClick={onClose}>
          {result ? "Done" : "Cancel"}
        </Button>
      </div>
      {error ? (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      ) : null}
      {result ? (
        <ul className="grid gap-1 text-xs" data-testid="save-flow-result">
          {result.saves.map((save) => (
            <li key={save.id}>
              {save.target.label}: {saveText(save)}
              {save.reasons.length > 0
                ? ` (${save.reasons.map(reasonText).join(", ")})`
                : ""}
            </li>
          ))}
          {result.offers.map((offer) => (
            <li key={offer.id} className="text-muted-foreground">
              Offered — {offerQuestion(offer)}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
