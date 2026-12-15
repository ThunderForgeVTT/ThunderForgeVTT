import { Badge } from "./badge";
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
} from "./popover";
import { cn } from "./utils";
import { aiAssistedLabel, type AiAssistedTagData } from "./ai-assisted-label";

export type { AiAssistedPerson, AiAssistedTagData } from "./ai-assisted-label";

export interface AiAssistedTagProps {
  tag: AiAssistedTagData;
  className?: string;
  "data-testid"?: string;
}

function when(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? iso
    : date.toLocaleDateString(undefined, { dateStyle: "medium" });
}

/**
 * Spec 107 FR-013: content written through an AI assistant connection says
 * so, wherever it is read. The badge opens an explanation: what was written
 * by which client for whom, who edited it since, and that only assistant
 * connections are tagged; text pasted in by hand cannot be told apart.
 */
export function AiAssistedTag({
  tag,
  className,
  "data-testid": testId = "ai-assisted-tag",
}: AiAssistedTagProps) {
  const label = aiAssistedLabel(tag);
  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          className={cn(
            "inline-flex max-w-full min-w-0 rounded-4xl focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-hidden",
            className,
          )}
          aria-label={`${label}. About this tag`}
          data-testid={testId}
        >
          <Badge variant="outline" className="cursor-pointer">
            {label}
          </Badge>
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        className="text-xs"
        data-testid={`${testId}-details`}
      >
        <PopoverHeader>
          <PopoverTitle>Written with an AI assistant</PopoverTitle>
          <PopoverDescription>
            First written by {tag.client}
            {tag.assistedFor
              ? ` for ${tag.assistedFor.displayName}`
              : ""} on {when(tag.firstAt)}.
            {tag.lastClient
              ? ` Most recently written by ${tag.lastClient}.`
              : ""}
          </PopoverDescription>
        </PopoverHeader>
        {tag.editedBy.length > 0 && (
          <p className="[overflow-wrap:anywhere]">
            Edited since by{" "}
            {tag.editedBy.map((person) => person.displayName).join(", ")}.
          </p>
        )}
        <p className="text-muted-foreground">
          Only writes made through an assistant connection are tagged. Text
          pasted in by hand cannot be detected, so an untagged page is not a
          promise that no AI was involved.
        </p>
      </PopoverContent>
    </Popover>
  );
}
