import "@/pages/world/lore/LoreMarkdownRenderer.scss";
import type { MouseEvent } from "react";
import { useNavigate } from "react-router-dom";
import { cn } from "@/lib/utils";

/**
 * Spec 012 (T027, T035): renders the server-produced, sanitized GFM HTML
 * (`renderedHtml` from `markdown::mod`, research.md §1) directly — the
 * server is the single source of rendering truth, so the client never
 * re-parses Markdown. Broken/unresolved `[[...]]` links are already
 * marked by the server (`markdown/links.rs`) as
 * `<span class="lore-link-broken" title="Unresolved link">`; this
 * component just styles whatever the server emits — it does not itself
 * decide resolution.
 *
 * Styling lives in the co-located `LoreMarkdownRenderer.scss`, not
 * Tailwind Typography `prose` utilities — that plugin was never actually
 * installed in this project, so an earlier version of this component's
 * `prose-*` classes silently did nothing (caught during UX verification).
 *
 * No client-side syntax-highlighter dependency is introduced here
 * (research.md §1 mentions shiki/highlight.js as an example, not a
 * requirement); code blocks render with comrak's own `<pre><code
 * class="language-...">` output styled via plain CSS, consistent with
 * this codebase not yet depending on a highlighter library.
 */
export interface LoreMarkdownRendererProps {
  html: string;
  className?: string;
}

/**
 * Spec 105 (T067): an in-text link opens inside the app, so the world's
 * frame stays and nothing reloads. A modified or middle click keeps the
 * browser's own behaviour (a new tab, a download).
 */
export function inAppLinkTarget(event: MouseEvent<HTMLElement>): string | null {
  if (
    event.defaultPrevented ||
    event.button !== 0 ||
    event.metaKey ||
    event.ctrlKey ||
    event.shiftKey ||
    event.altKey
  ) {
    return null;
  }
  const anchor = (event.target as Element).closest?.("a.lore-link");
  const href = anchor?.getAttribute("href");
  return href && href.startsWith("/") ? href : null;
}

export function LoreMarkdownRenderer({
  html,
  className,
}: LoreMarkdownRendererProps) {
  const navigate = useNavigate();
  return (
    // The links inside are real anchors, reachable and followed by keyboard
    // as anchors are; the click only changes how the page gets there.
    <div
      className={cn("lore-markdown [overflow-wrap:anywhere]", className)}
      data-testid="lore-markdown-rendered"
      onClick={(event) => {
        const href = inAppLinkTarget(event);
        if (href) {
          event.preventDefault();
          navigate(href);
        }
      }}
      // Safe: `html` is server-rendered via comrak with `unsafe_` off, piped
      // through `ammonia` for allowlist sanitization (research.md §1) — this
      // is not raw, unsanitized user input.
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}
