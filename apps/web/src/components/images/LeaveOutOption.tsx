import { Label } from "@thunderforge/ui/label.tsx";
import { Textarea } from "@thunderforge/ui/textarea.tsx";
import type { LeaveOutMode } from "./promptGuidance";

/**
 * Spec 116: the "Leave out" field where the connected model uses it, the
 * field with a note where a generator did not say, and otherwise honest
 * guidance on steering a model that cannot leave things out. Loaded with
 * the Generate dialog, never on its own.
 */
export interface LeaveOutOptionProps {
  mode: LeaveOutMode;
  value: string;
  onChange: (value: string) => void;
  modelLabel: string | null;
  tips: string[];
  /** "Generate again from this" text the current model will not use. */
  carried: string;
}

export function LeaveOutOption({
  mode,
  value,
  onChange,
  modelLabel,
  tips,
  carried,
}: LeaveOutOptionProps) {
  if (mode === "tips") {
    return (
      <div
        className="grid gap-1 rounded-md border border-border p-3 text-sm"
        data-testid="generate-image-prompt-tips"
      >
        <p>
          {modelLabel ?? "This model"} draws what it is told and cannot leave
          things out.
        </p>
        <ul className="list-disc pl-5 text-muted-foreground">
          {tips.map((tip) => (
            <li key={tip}>{tip}</li>
          ))}
        </ul>
        {carried.trim() ? (
          <p data-testid="generate-image-carried-negative">
            The earlier picture left out “{carried.trim()}”. This model will not
            use that; fold what matters into the description.
          </p>
        ) : null}
      </div>
    );
  }
  return (
    <div className="grid gap-1">
      <Label htmlFor="generate-image-negative">Leave out</Label>
      <Textarea
        id="generate-image-negative"
        data-testid="generate-image-negative"
        maxLength={1000}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
      {mode === "field-may-be-ignored" ? (
        <p
          className="text-xs text-muted-foreground"
          data-testid="generate-image-negative-unknown"
        >
          This generator did not say whether it uses this; it may be ignored.
        </p>
      ) : null}
    </div>
  );
}
