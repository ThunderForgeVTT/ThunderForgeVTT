import type { GeneratorChoice as Choice } from "@/api/imageGeneration";
import { generatorStateWords, generatorUsable } from "./generatorChoice";

/**
 * Spec 125 (contracts/ui.md): which generator makes the picture, shown when
 * there is more than one to choose from. Each option says how it stands;
 * one that cannot be used now is shown, disabled, with the reason.
 */
export interface GeneratorChoiceProps {
  choices: readonly Choice[];
  /** The chosen share id; null for one's own generator. */
  value: string | null;
  onChange: (shareId: string | null) => void;
  /** Whether a share's rules leave this picture out. */
  notForThisPicture: (choice: Choice) => boolean;
  disabled?: boolean;
}

export function GeneratorChoice({
  choices,
  value,
  onChange,
  notForThisPicture,
  disabled,
}: GeneratorChoiceProps) {
  return (
    <fieldset className="grid gap-1" data-testid="generator-choice">
      <legend className="mb-1 text-sm font-medium">Generator</legend>
      {choices.map((choice) => {
        const context = { notForThisPicture: notForThisPicture(choice) };
        const usable = generatorUsable(choice, context);
        const id = `generator-choice-${choice.shareId ?? "own"}`;
        return (
          <label
            key={choice.shareId ?? "own"}
            htmlFor={id}
            className={`flex items-center gap-2 text-sm ${usable ? "" : "text-muted-foreground"}`}
          >
            <input
              id={id}
              type="radio"
              name="generator-choice"
              checked={value === choice.shareId}
              disabled={disabled || !usable}
              onChange={() => onChange(choice.shareId)}
            />
            <span>
              {choice.label} — {generatorStateWords(choice, context)}
            </span>
          </label>
        );
      })}
    </fieldset>
  );
}
