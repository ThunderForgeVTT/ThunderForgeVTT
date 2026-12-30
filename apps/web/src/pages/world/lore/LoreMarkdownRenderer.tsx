import "@/pages/world/lore/LoreMarkdownRenderer.scss";
import { useEffect, useRef, useState, type MouseEvent } from "react";
import { useNavigate } from "react-router-dom";
import { routeOf } from "@/lib/appHref";
import { cn } from "@/lib/utils";
import type { LoreLeadRecord } from "@/types/lore";
import { useLinkPreview } from "@/pages/world/lore/LoreLinkPreview";
import {
  documentKind,
  LoreDocumentView,
} from "@/pages/world/lore/LoreDocumentView";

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
  /** Spec 108 (US1): the image the opening paragraph wraps around. */
  lead?: LoreLeadRecord | null;
  /** Spec 108 (US1): the opening paragraph's first letter set large. */
  /** Spec 108 (FR-013): a red link was clicked; write the entry it asks for. */
  onWriteMissing?: (title: string) => void;
  /** Spec 108 (FR-017): previews of the entries this text links to. */
  worldId?: string;
  dropCap?: boolean;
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
  lead,
  dropCap,
  onWriteMissing,
  worldId,
}: LoreMarkdownRendererProps) {
  const navigate = useNavigate();
  const [shown, setShown] = useState<{ html: string; kind: string } | null>(
    null,
  );
  const proseRef = useRef<HTMLDivElement>(null);
  const preview = useLinkPreview(worldId);
  // Documents are reachable and opened by keyboard as by pointer.
  useEffect(() => {
    proseRef.current?.querySelectorAll("aside.lore-doc").forEach((aside) => {
      aside.setAttribute("tabindex", "0");
      aside.setAttribute("role", "button");
      aside.setAttribute("aria-label", "Show this document on its own");
    });
  }, [html]);
  const prose = (
    // The links inside are real anchors, reachable and followed by keyboard
    // as anchors are; the click only changes how the page gets there.
    <div
      className={cn(
        "lore-markdown [overflow-wrap:anywhere]",
        dropCap && "lore-drop-cap",
        className,
      )}
      ref={proseRef}
      data-testid="lore-markdown-rendered"
      onKeyDown={(event) => {
        const target = event.target as Element;
        if (
          (event.key === "Enter" || event.key === " ") &&
          target.matches("aside.lore-doc")
        ) {
          event.preventDefault();
          setShown({ html: target.outerHTML, kind: documentKind(target) });
        }
      }}
      onClick={(event) => {
        // Spec 108 (FR-006): a document opens on its own when clicked
        // anywhere but on a link inside it.
        const aside = (event.target as Element).closest?.("aside.lore-doc");
        if (aside && !(event.target as Element).closest("a")) {
          setShown({ html: aside.outerHTML, kind: documentKind(aside) });
          return;
        }
        const missing = (event.target as Element).closest?.(
          "a.lore-link-missing",
        );
        if (missing) {
          event.preventDefault();
          const title = missing.getAttribute("data-title");
          if (title && onWriteMissing) onWriteMissing(title);
          return;
        }
        const href = inAppLinkTarget(event);
        if (href) {
          event.preventDefault();
          navigate(routeOf(href));
        }
      }}
      onMouseOver={(event) => preview.show(event.target as Element)}
      onFocus={(event) => preview.show(event.target as Element)}
      onMouseOut={(event) =>
        preview.hide(event.relatedTarget as Element | null)
      }
      onBlur={() => preview.hide(null)}
      // Safe: `html` is server-rendered via comrak with `unsafe_` off, piped
      // through `ammonia` for allowlist sanitization (research.md §1) — this
      // is not raw, unsanitized user input.
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
  const documentView = (
    <LoreDocumentView
      html={shown?.html ?? null}
      kind={shown?.kind ?? "handout"}
      onClose={() => setShown(null)}
    />
  );
  if (!lead) {
    return (
      <>
        {prose}
        {documentView}
        {preview.card}
      </>
    );
  }
  // Spec 108 (US1): a book's first page. The lead image floats beside the
  // opening paragraph on a wide page and sits above it on a narrow one;
  // the first heading clears it, so it never runs past the opening.
  return (
    <div className="lore-book flow-root">
      <figure className="lore-lead" data-testid="lore-lead">
        <img src={lead.url} alt={lead.caption ?? ""} decoding="async" />
        {lead.caption ? <figcaption>{lead.caption}</figcaption> : null}
      </figure>
      {prose}
      {documentView}
      {preview.card}
    </div>
  );
}
