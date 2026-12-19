import "@/pages/world/lore/LoreMarkdownRenderer.scss";
import "./SheetMarkdown.scss";
import { useMemo } from "react";
import { cn } from "@/lib/utils";
import { renderSheetMarkdown } from "./sheetMarkdown";

/**
 * Spec 120: the rendered block. Its own chunk, with the parser and the
 * sanitiser, fetched the first time a sheet shows written text.
 */
export default function SheetMarkdownBody({
  text,
  className,
  testId,
}: {
  text: string;
  className?: string;
  testId?: string;
}) {
  const html = useMemo(() => renderSheetMarkdown(text), [text]);
  return (
    <div
      className={cn(
        "lore-markdown sheet-markdown min-w-0 [overflow-wrap:anywhere]",
        className,
      )}
      data-testid={testId}
      data-markdown="rendered"
      // Safe by construction: `renderSheetMarkdown` escapes raw HTML, keeps
      // only web and mail links, and is sanitised again in the browser.
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}
