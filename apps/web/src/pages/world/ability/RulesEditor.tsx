import { useEffect, useState } from "react";
import {
  getAbilityRules,
  getItemRules,
  setAbilityRules,
  setItemRules,
} from "@/api/saves";
import {
  getAbilityRulesStatus,
  getItemRulesStatus,
  type RulesStatus,
} from "@/api/rules";
import { RulesStatusBadge } from "@/components/rules/RulesStatusBadge";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { useWorldSystemConditions } from "@/hooks/useWorldSystemConditions";
import type { AttackFieldsOwner } from "./AttackFieldsEditor";
import {
  type RulesForm,
  formOfRules,
  rulesOfForm,
  type DamageChoice,
} from "./rulesForm";

export interface RulesEditorProps {
  worldId: string;
  owner: AttackFieldsOwner;
  canEdit: boolean;
  /** A Game Master may mark the entry "needs a ruling". */
  isGm?: boolean;
}

const DAMAGE: { value: DamageChoice; label: string }[] = [
  { value: "full", label: "Full damage" },
  { value: "half", label: "Half damage" },
  { value: "none", label: "No damage" },
];

/**
 * The rules an ability or item runs by (spec 126 R8, T054): its saving
 * throw, what a failure and a success do, a repeat, concentration, how long
 * it lasts, and a widened critical range. The app's path for
 * `setAbilityRules` and `setItemRules`; the server checks the block against
 * the world's system and says where it is wrong.
 */
export function RulesEditor({
  worldId,
  owner,
  canEdit,
  isGm = false,
}: RulesEditorProps) {
  const { conditions } = useWorldSystemConditions(worldId);
  const [stored, setStored] = useState<Record<string, unknown> | null>(null);
  const [form, setForm] = useState<RulesForm>(formOfRules(null));
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [status, setStatus] = useState<RulesStatus | null>(null);
  const [statusAsked, setStatusAsked] = useState(0);

  useEffect(() => {
    const read =
      owner.kind === "ability"
        ? getAbilityRulesStatus(owner.id)
        : getItemRulesStatus(owner.id);
    read.then(setStatus).catch(() => undefined);
  }, [owner.kind, owner.id, statusAsked]);

  useEffect(() => {
    const read =
      owner.kind === "ability"
        ? getAbilityRules(owner.id)
        : getItemRules(owner.id);
    read
      .then((rules) => {
        const block = (rules as Record<string, unknown> | null) ?? null;
        setStored(block);
        setForm(formOfRules(block));
      })
      .catch(() => undefined);
  }, [owner.kind, owner.id]);

  const set = <K extends keyof RulesForm>(key: K, value: RulesForm[K]) =>
    setForm((f) => ({ ...f, [key]: value }));

  const save = async () => {
    setBusy(true);
    setMessage(null);
    try {
      const rules = rulesOfForm(form, stored);
      const written =
        owner.kind === "ability"
          ? await setAbilityRules(owner.id, rules)
          : await setItemRules(owner.id, rules);
      setStored((written as Record<string, unknown> | null) ?? null);
      setMessage("Saved");
      setStatusAsked((n) => n + 1);
    } catch (err) {
      setMessage(
        err instanceof Error ? err.message : "Saving the rules failed",
      );
    } finally {
      setBusy(false);
    }
  };

  const toggleCondition = (
    side: "failConditions" | "successConditions",
    id: string,
  ) =>
    set(
      side,
      form[side].includes(id)
        ? form[side].filter((c) => c !== id)
        : [...form[side], id],
    );

  const input = "rounded border border-border bg-background px-1";
  const disabled = !canEdit || busy;

  return (
    <Card className="grid gap-3 p-4" data-testid="rules-editor">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <h3 className="font-semibold">Rules</h3>
        {status ? (
          <RulesStatusBadge
            status={status}
            mark={
              isGm
                ? {
                    worldId,
                    entryKind: owner.kind,
                    entryId: owner.id,
                    onChanged: () => setStatusAsked((n) => n + 1),
                  }
                : undefined
            }
          />
        ) : null}
      </div>
      <fieldset className="grid gap-2" disabled={disabled}>
        <legend className="text-sm font-medium">Saving throw</legend>
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={form.hasSave}
            onChange={(e) => set("hasSave", e.target.checked)}
            data-testid="rules-has-save"
          />
          It calls for a saving throw
        </label>
        {form.hasSave ? (
          <div className="grid gap-2 pl-4">
            <label className="grid gap-0.5 text-sm">
              Ability (the system's save ability id)
              <input
                className={input}
                value={form.ability}
                onChange={(e) => set("ability", e.target.value)}
                data-testid="rules-save-ability"
              />
            </label>
            <div className="flex flex-wrap items-center gap-3 text-sm">
              <label className="flex items-center gap-1">
                <input
                  type="radio"
                  name="rules-dc"
                  checked={form.dcFromCaster}
                  onChange={() => set("dcFromCaster", true)}
                />
                DC from the caster
              </label>
              <label className="flex items-center gap-1">
                <input
                  type="radio"
                  name="rules-dc"
                  checked={!form.dcFromCaster}
                  onChange={() => set("dcFromCaster", false)}
                />
                Fixed DC
              </label>
              {!form.dcFromCaster ? (
                <input
                  type="number"
                  className={`${input} w-20`}
                  value={form.dcFixed}
                  onChange={(e) => set("dcFixed", e.target.value)}
                  aria-label="Fixed DC"
                  data-testid="rules-save-dc"
                />
              ) : null}
            </div>
            {(
              [
                ["On a failure", "failDamage", "failConditions"],
                ["On a success", "successDamage", "successConditions"],
              ] as const
            ).map(([title, damageKey, conditionsKey]) => (
              <div key={title} className="grid gap-1 text-sm">
                <span className="font-medium">{title}</span>
                <select
                  className={input}
                  value={form[damageKey]}
                  onChange={(e) =>
                    set(damageKey, e.target.value as DamageChoice)
                  }
                  aria-label={`${title}: damage`}
                >
                  {DAMAGE.map((d) => (
                    <option key={d.value} value={d.value}>
                      {d.label}
                    </option>
                  ))}
                </select>
                <div className="flex flex-wrap gap-2">
                  {conditions.map((c) => (
                    <label
                      key={c.id}
                      className="flex items-center gap-1 text-xs"
                    >
                      <input
                        type="checkbox"
                        checked={form[conditionsKey].includes(c.id)}
                        onChange={() => toggleCondition(conditionsKey, c.id)}
                      />
                      {c.label}
                    </label>
                  ))}
                </div>
              </div>
            ))}
            <label className="grid gap-0.5 text-sm">
              Repeated
              <select
                className={input}
                value={form.repeat}
                onChange={(e) =>
                  set("repeat", e.target.value as RulesForm["repeat"])
                }
              >
                <option value="">Not repeated</option>
                <option value="end_of_turn">
                  At the end of each of its turns
                </option>
                <option value="start_of_turn">
                  At the start of each of its turns
                </option>
              </select>
            </label>
          </div>
        ) : null}
      </fieldset>
      <fieldset className="grid gap-2" disabled={disabled}>
        <legend className="text-sm font-medium">Lasting</legend>
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={form.concentration}
            onChange={(e) => set("concentration", e.target.checked)}
          />
          Concentration
        </label>
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <select
            className={input}
            value={form.durationKind}
            onChange={(e) =>
              set("durationKind", e.target.value as RulesForm["durationKind"])
            }
            aria-label="Duration"
          >
            <option value="">Instantaneous</option>
            <option value="rounds">Rounds</option>
            <option value="minutes">Minutes</option>
            <option value="end_of_next_turn">
              Until the end of the caster's next turn
            </option>
            <option value="start_of_next_turn">
              Until the start of the caster's next turn
            </option>
          </select>
          {form.durationKind === "rounds" || form.durationKind === "minutes" ? (
            <input
              type="number"
              min={1}
              className={`${input} w-20`}
              value={form.durationAmount}
              onChange={(e) => set("durationAmount", e.target.value)}
              aria-label="How many"
            />
          ) : null}
        </div>
      </fieldset>
      <fieldset className="grid gap-2" disabled={disabled}>
        <legend className="text-sm font-medium">Critical range</legend>
        <label className="flex flex-wrap items-center gap-2 text-sm">
          Lowest natural roll that crits
          <input
            type="number"
            min={2}
            className={`${input} w-16`}
            value={form.criticalFrom}
            onChange={(e) => set("criticalFrom", e.target.value)}
            data-testid="rules-critical-from"
          />
        </label>
        <label className="grid gap-0.5 text-sm">
          Why (shown with the roll)
          <input
            className={input}
            value={form.criticalSource}
            onChange={(e) => set("criticalSource", e.target.value)}
          />
        </label>
      </fieldset>
      {canEdit ? (
        <div className="flex items-center gap-2">
          <Button
            type="button"
            size="sm"
            disabled={busy}
            onClick={() => void save()}
          >
            Save rules
          </Button>
          {message ? (
            <span role="status" className="text-xs text-muted-foreground">
              {message}
            </span>
          ) : null}
        </div>
      ) : null}
    </Card>
  );
}
