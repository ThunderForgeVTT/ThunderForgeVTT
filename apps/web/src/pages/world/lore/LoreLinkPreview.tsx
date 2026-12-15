import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { getLoreLinkPreview, type LoreLinkPreviewRecord } from "@/api/lore";
import { LoreThumb } from "@/pages/world/lore/LoreCover";

/** How long a pointer rests on a link before its preview is fetched. */
const REST_MS = 350;
const LORE_HREF = /\/world\/[^/]+\/lore\/([^/?#]+)\/view/;

// One fetch per entry per page load; a preview is the same for the
// session, and hovering a link twice should not ask twice.
const cache = new Map<string, Promise<LoreLinkPreviewRecord | null>>();

function fetchPreview(worldId: string, entryId: string) {
  const key = `${worldId}|${entryId}`;
  let found = cache.get(key);
  if (!found) {
    found = getLoreLinkPreview(worldId, entryId).catch(() => null);
    cache.set(key, found);
  }
  return found;
}

type Shown = { preview: LoreLinkPreviewRecord; rect: DOMRect };

/**
 * Spec 108 (FR-017): resting on a link to a lore entry shows its cover and
 * opening lines; leaving it, or focus moving on, puts the preview away. The
 * server answers no preview for an entry the reader may not see, so a
 * preview never says more than the link does.
 */
export function useLinkPreview(worldId: string | undefined): {
  show: (target: Element) => void;
  hide: (next: Element | null) => void;
  card: ReactNode;
} {
  const [shown, setShown] = useState<Shown | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const current = useRef<Element | null>(null);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const show = useCallback(
    (target: Element) => {
      if (!worldId) return;
      const anchor = target.closest?.("a.lore-link");
      const entryId = anchor?.getAttribute("href")?.match(LORE_HREF)?.[1];
      if (!anchor || !entryId || anchor === current.current) return;
      current.current = anchor;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => {
        void fetchPreview(worldId, entryId).then((preview) => {
          if (preview && current.current === anchor) {
            setShown({ preview, rect: anchor.getBoundingClientRect() });
          }
        });
      }, REST_MS);
    },
    [worldId],
  );

  const hide = useCallback((next: Element | null) => {
    if (next && current.current?.contains(next)) return;
    current.current = null;
    window.clearTimeout(timer.current);
    setShown(null);
  }, []);

  const card = shown
    ? createPortal(<PreviewCard {...shown} />, document.body)
    : null;
  return { show, hide, card };
}

function PreviewCard({ preview, rect }: Shown) {
  // Below the link where there is room, above it where there is not.
  const width = Math.min(320, window.innerWidth - 16);
  const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
  const below = rect.bottom + 8;
  const fitsBelow = below + 180 < window.innerHeight;
  return (
    <div
      role="tooltip"
      data-testid="lore-link-preview"
      className="pointer-events-none fixed z-50 grid gap-2 rounded-lg border bg-popover p-3 text-popover-foreground shadow-lg"
      style={{
        width,
        left,
        ...(fitsBelow
          ? { top: below }
          : { bottom: window.innerHeight - rect.top + 8 }),
      }}
    >
      <div className="flex items-center gap-2">
        <LoreThumb cover={preview.cover} size="md" />
        <p className="font-semibold leading-tight">{preview.title}</p>
      </div>
      {preview.excerpt ? (
        <p className="line-clamp-4 text-sm text-muted-foreground">
          {preview.excerpt}
        </p>
      ) : null}
    </div>
  );
}
