import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import type { LoreCoverRecord } from "@/types/lore";

/** The focal point as CSS, so every crop keeps it in frame (spec 108 FR-002). */
export function focalPosition(
  cover: Pick<LoreCoverRecord, "focalX" | "focalY">,
) {
  const x = Math.round(Math.min(1, Math.max(0, cover.focalX)) * 100);
  const y = Math.round(Math.min(1, Math.max(0, cover.focalY)) * 100);
  return `${x}% ${y}%`;
}

export interface LoreCoverProps {
  cover: LoreCoverRecord;
  children?: ReactNode;
  className?: string;
}

/**
 * Spec 108 (US1): the cover across the top of an entry, fading into the
 * page, with the title set over its foot. The banner's height is fixed by
 * the layout, never by the image, so the text below is readable before
 * the picture arrives (SC-006).
 */
export function LoreCover({ cover, children, className }: LoreCoverProps) {
  return (
    <header
      className={cn(
        "relative isolate overflow-hidden rounded-xl bg-muted",
        "h-[clamp(11rem,34vw,24rem)]",
        className,
      )}
      data-testid="lore-cover"
    >
      <img
        src={cover.url}
        alt=""
        decoding="async"
        className="absolute inset-0 -z-10 size-full object-cover"
        style={{ objectPosition: focalPosition(cover) }}
        data-testid="lore-cover-image"
      />
      {/* The fade into the page, in either theme. */}
      <div
        aria-hidden
        className="absolute inset-0 -z-10 bg-gradient-to-t from-background via-background/55 to-transparent"
      />
      {children ? (
        <div className="absolute inset-x-0 bottom-0 p-4 sm:p-6">{children}</div>
      ) : null}
    </header>
  );
}

export interface LoreThumbProps {
  cover: LoreCoverRecord | null | undefined;
  /** Square edge, in rem-based Tailwind units. */
  size?: "sm" | "md";
  className?: string;
}

/** Spec 108 (FR-007): an entry's cover, small, wherever it is listed. */
export function LoreThumb({ cover, size = "sm", className }: LoreThumbProps) {
  if (!cover) {
    return null;
  }
  return (
    <img
      src={cover.thumbnailUrl}
      alt=""
      loading="lazy"
      decoding="async"
      className={cn(
        "shrink-0 rounded-md bg-muted object-cover",
        size === "sm" ? "size-8" : "size-14",
        className,
      )}
      style={{ objectPosition: focalPosition(cover) }}
      data-testid="lore-thumb"
    />
  );
}
