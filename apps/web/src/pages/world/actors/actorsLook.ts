import type { GalleryView } from "@thunderforge/ui/gallery/Gallery.tsx";

/**
 * Spec 132 FR-016, FR-017: how the gallery is drawn, remembered on this
 * device. What it shows is in the address instead, so a link shares the
 * search and not somebody's taste.
 */
export interface ActorsLook {
  view: GalleryView;
  portraits: boolean;
}

const STORAGE_KEY = "tf:actors-look";

export const DEFAULT_LOOK: ActorsLook = { view: "grid", portraits: true };

/** Anything unreadable, or a browser that can't remember, is the default. */
export function readStoredLook(): ActorsLook {
  try {
    const stored = JSON.parse(
      window.localStorage.getItem(STORAGE_KEY) ?? "null",
    ) as Partial<ActorsLook> | null;
    return {
      view: stored?.view === "table" ? "table" : DEFAULT_LOOK.view,
      portraits: stored?.portraits !== false,
    };
  } catch {
    return DEFAULT_LOOK;
  }
}

export function storeLook(look: ActorsLook): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(look));
  } catch {
    // The choice lasts one visit; what was chosen is already on the screen.
  }
}
