import { useState } from "react";
import { postGraphQL } from "@/api/graphqlClient";
import { Input } from "@thunderforge/ui/input.tsx";

export interface DamageTypeFieldProps {
  kind: "ability" | "item";
  effectId: string;
  /** The effect's damage type as read with it, when the reader asked. */
  initial?: string | null;
}

/**
 * A damage effect's type (spec 126 R10): the app's path for
 * `setAbilityEffectDamageType` and `setItemEffectDamageType`. The type must
 * be one the world's system declares; the server says so when it is not.
 */
export function DamageTypeField({
  kind,
  effectId,
  initial,
}: DamageTypeFieldProps) {
  const [value, setValue] = useState(initial ?? "");
  const [message, setMessage] = useState<string | null>(null);
  const mutation =
    kind === "ability"
      ? "setAbilityEffectDamageType"
      : "setItemEffectDamageType";

  // A new value from the server replaces what is typed (React's
  // "adjust state when a prop changes" pattern, not an effect).
  const [seen, setSeen] = useState(initial);
  if (seen !== initial) {
    setSeen(initial);
    setValue(initial ?? "");
  }

  const save = async (next: string) => {
    setMessage(null);
    try {
      const variables = { effectId, damageType: next.trim() || null };
      if (kind === "ability") {
        await postGraphQL(
          `mutation SetAbilityEffectDamageType($effectId: UUID!, $damageType: String) {
            setAbilityEffectDamageType(effectId: $effectId, damageType: $damageType)
          }`,
          variables,
        );
      } else {
        await postGraphQL(
          `mutation SetItemEffectDamageType($effectId: UUID!, $damageType: String) {
            setItemEffectDamageType(effectId: $effectId, damageType: $damageType)
          }`,
          variables,
        );
      }
      setMessage("Saved");
    } catch (err) {
      setMessage(err instanceof Error ? err.message : `${mutation} failed`);
    }
  };

  return (
    <label className="col-span-full flex items-center gap-2 text-xs">
      Damage type
      <Input
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={(e) => {
          if (e.target.value !== (initial ?? "")) void save(e.target.value);
        }}
        aria-label="Damage type"
        className="max-w-40"
      />
      {message ? <span role="status">{message}</span> : null}
    </label>
  );
}
