/** Spec 129: a picture another was painted from. Everything but `removed`
 * is null for whoever may not change what it shows. */
export interface PaintedFrom {
  kind: "SHEET" | "VIEW" | "PORTRAIT" | null;
  version: number | null;
  removed: boolean;
  name: string | null;
}

const KIND_WORDS = { SHEET: "sheet", VIEW: "view", PORTRAIT: "portrait" };

/** Spec 129 FR-030: what a picture was painted from, in words; null when it
 * was painted from none. */
export function paintedFromText(
  references: PaintedFrom[] | undefined,
): string | null {
  if (!references || references.length === 0) return null;
  const named = references.flatMap(({ kind, version, removed, name }) =>
    name === null || kind === null
      ? []
      : [
          `${name}, ${KIND_WORDS[kind]}${version === null ? "" : ` version ${version}`}${
            removed ? " (since removed)" : ""
          }`,
        ],
  );
  const others = references.length - named.length;
  if (named.length === 0)
    return others === 1
      ? "A reference picture was used"
      : `${others} reference pictures were used`;
  return [
    ...named,
    ...(others === 0 ? [] : [others === 1 ? "one other" : `${others} others`]),
  ].join("; ");
}

/** Spec 116: the "Left out" line of a generated picture's record. */
export function leftOutText(record: {
  negativePrompt: string;
  negativePromptUsed?: boolean | null;
}): string | null {
  if (!record.negativePrompt) return null;
  return record.negativePromptUsed === false
    ? `${record.negativePrompt} (not used by this model)`
    : record.negativePrompt;
}
