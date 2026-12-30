import type {
  ReferenceSupport,
  UsedPictureReference,
} from "@/api/imageGeneration";
import type { SuggestedReference } from "@/api/pictureReferences";

/** The most characters one picture can be painted from (FR-010). */
export const MAX_CHARACTERS = 3;

/** Spec 129: a character or a place that can be added to a picture. */
export interface ReferenceSubject {
  /** What stands for it: a character's sheet, or one of a place's views. */
  kind: "SHEET" | "VIEW";
  /** The character or the location, not the view. */
  id: string;
  name: string;
  /** Where its reference picture is drawn. */
  drawAt: string;
}

/** Who can still be added: nobody twice, and nobody past the limit. Places
 * stay: another one takes the place of the first. */
export function addable(
  subjects: ReferenceSubject[],
  references: SuggestedReference[],
): ReferenceSubject[] {
  return subjects.filter(
    (s) =>
      s.kind === "VIEW" ||
      (!atCharacterLimit(references) &&
        !references.some((r) => r.kind === "SHEET" && r.id === s.id)),
  );
}

export function atCharacterLimit(references: SuggestedReference[]): boolean {
  return references.filter((r) => r.kind === "SHEET").length >= MAX_CHARACTERS;
}

/**
 * Spec 129 (FR-023): what to say before players can see someone hidden from
 * them. The server says that something is hidden, not what, so one
 * reference is named and several are not.
 */
export function hiddenNotice(references: UsedPictureReference[]): string {
  const who =
    references.length === 1 && references[0].name
      ? references[0].name
      : "something this was painted from";
  return `Players can't see ${who} yet, and they will be able to see this picture.`;
}

/** Paints from `view` in place of any other view, or from none. The order
 * of the rest is kept: it is the order the generator is given. */
export function withView(
  references: SuggestedReference[],
  view: SuggestedReference | null,
): SuggestedReference[] {
  const at = references.findIndex((r) => r.kind === "VIEW");
  if (at === -1) return view ? [...references, view] : references;
  return references.flatMap((r, i) => (i !== at ? [r] : view ? [view] : []));
}

/**
 * Spec 129 (FR-013): why the chosen generator can't be asked for a picture
 * painted from others, or null when it can, or when nothing is painted from.
 * The person is told, and takes the pictures off themselves: they are never
 * dropped quietly.
 */
export function cannotPaintReason(
  support: ReferenceSupport | null,
  usesPictures: boolean,
): string | null {
  if (!usesPictures || support === "SUPPORTED") return null;
  if (support === "UNSUPPORTED")
    return "This generator cannot paint from reference pictures.";
  return "This generator has not said whether it can paint from reference pictures, so it can't be asked to.";
}
