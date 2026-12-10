/**
 * Spec 104 data-model "Content set": the text that stress content is made
 * of, shared by the web host's GraphQL mock and the demo's world generator
 * so both stress a page with the same names.
 *
 * Deterministic: the same seed gives the same text on every run.
 */
export type Content = "ordinary" | "stress" | "empty";

export function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

const WORDS = [
  "Ashen",
  "Vale",
  "Thorn",
  "Lantern",
  "Hollow",
  "Ember",
  "Crown",
  "Mire",
  "Gale",
  "Rook",
  "Cinder",
  "Marsh",
];

/** One word with no break opportunity, as a name in an unspaced script. */
export const UNBROKEN =
  "Ashenvalethornlanternhollowembercrownmiregalerookcindermarshfrostspire";
export const LONG_TOKEN = `${UNBROKEN}${UNBROKEN}${UNBROKEN}`.slice(0, 200);

export const words = (seed: number, count: number) =>
  Array.from(
    { length: count },
    (_, i) => WORDS[(seed + i * 7) % WORDS.length],
  ).join(" ");

/** A stress name: 80+ characters, every third one a single unbroken word. */
export function stressName(seed: string): string {
  const h = hash(seed);
  return h % 3 === 0
    ? LONG_TOKEN.slice(0, 84)
    : `${words(h, 14)} ${words(h + 3, 4)}`.slice(0, 96);
}

/** Stress prose: sixty words with a 200-character token in the middle. */
export function stressText(seed: string): string {
  const h = hash(seed);
  return `${words(h, 30)} ${LONG_TOKEN} ${words(h + 5, 30)}`;
}
