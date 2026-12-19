import { lazy, Suspense } from "react";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import { cn } from "@/lib/utils";

const SheetMarkdownBody = lazy(
  retryImport(() => import("./SheetMarkdownBody")),
);

/**
 * Spec 120 (FR-009, FR-010): a sheet's own words as Markdown, offered to
 * packs as `Markdown` from `@thunderforge/host`. The renderer is loaded on
 * first use; until it arrives the text is shown as written, so nothing
 * jumps from empty to full.
 */
export function SheetMarkdown({
  text,
  className,
  testId,
}: {
  text: string;
  className?: string;
  testId?: string;
}) {
  return (
    <Suspense
      fallback={
        <p
          className={cn(
            "text-sm whitespace-pre-wrap [overflow-wrap:anywhere]",
            className,
          )}
          data-testid={testId}
          data-markdown="pending"
        >
          {text}
        </p>
      }
    >
      <SheetMarkdownBody text={text} className={className} testId={testId} />
    </Suspense>
  );
}
