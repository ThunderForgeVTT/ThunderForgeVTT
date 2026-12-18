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
