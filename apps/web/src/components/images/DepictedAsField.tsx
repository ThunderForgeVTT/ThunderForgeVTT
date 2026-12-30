import { useId } from "react";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import {
  DEPICTED_CHOICES,
  disagreement,
  MAX_DEPICTED_WORDS,
  type DepictedAnswer,
} from "./depictedAs";

/**
 * Spec 131 (contracts/ui.md): asked before a character's sheet is drawn or
 * uploaded. Nothing is chosen for the person, and a description that says
 * otherwise is pointed out, never refused.
 */
export function DepictedAsField({
  value,
  onChange,
  subject,
  disabled,
  testId,
}: {
  value: DepictedAnswer;
  onChange: (value: DepictedAnswer) => void;
  /** The short description, to say when it disagrees. */
  subject: string;
  disabled?: boolean;
  testId: string;
}) {
  const id = useId();
  const notice = disagreement(subject, value);
  return (
    <fieldset className="grid min-w-0 gap-1" data-testid={testId}>
      <legend className="mb-1 text-sm font-medium">
        Is the character a woman, a man or something else?
      </legend>
      <div className="flex flex-wrap gap-x-4">
        {DEPICTED_CHOICES.map((choice) => (
          <label
            key={choice.value}
            className="flex min-h-11 items-center gap-2 text-sm"
          >
            <input
              type="radio"
              name={id}
              className="size-4"
              checked={value.depictedAs === choice.value}
              disabled={disabled}
              onChange={() => onChange({ ...value, depictedAs: choice.value })}
            />
            {choice.label}
          </label>
        ))}
      </div>
      {value.depictedAs === "SOMETHING_ELSE" ? (
        <div className="grid gap-1">
          <Label htmlFor={`${id}-words`}>In your own words (optional)</Label>
          <Input
            id={`${id}-words`}
            data-testid={`${testId}-words`}
            maxLength={MAX_DEPICTED_WORDS}
            placeholder="a brass construct"
            disabled={disabled}
            value={value.depictedWords}
            onChange={(e) =>
              onChange({ ...value, depictedWords: e.target.value })
            }
          />
        </div>
      ) : null}
      <p
        role="status"
        className="text-xs text-muted-foreground"
        data-testid={`${testId}-notice`}
      >
        {notice}
      </p>
    </fieldset>
  );
}
