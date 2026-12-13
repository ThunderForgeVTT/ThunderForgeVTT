import type { ReactNode } from "react";
import type { WorldImage } from "@/types/world";

/**
 * Spec 105 (FR-031): the world's background, behind every page of it.
 *
 * Pinned to the viewport (`background-attachment: fixed`) so it stays put
 * while the page scrolls over it, and covered by the page's own surface at
 * 88% in either theme, so the picture is a mood and never competes with the
 * text. A wrapper rather than a fixed layer underneath: the app's layout
 * paints its own surface, which would hide anything behind it. Phones that
 * ignore `fixed` (iOS Safari) scroll it with the page, which is fine.
 */
export function WorldBackdrop({
  image,
  children,
}: {
  image: WorldImage | null | undefined;
  children: ReactNode;
}) {
  if (!image) return <>{children}</>;
  return (
    <div
      className="min-h-full bg-cover bg-fixed bg-center"
      style={{ backgroundImage: `url("${image.url}")` }}
      data-testid="world-backdrop"
    >
      <div className="min-h-full bg-background/88">{children}</div>
    </div>
  );
}
