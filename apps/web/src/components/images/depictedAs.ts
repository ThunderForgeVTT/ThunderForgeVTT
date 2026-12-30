import type { DepictedAs } from "@/api/pictureReferences";
import wordList from "../../../../../config/depicted-words.json";

/**
 * Spec 131: whether a character is a woman, a man or something else, which
 * its sheet and every later picture then say. The server decides what the
 * generator reads (`picture_references/depicted.rs`); this only says so
 * when the description and the answer disagree, from the same word list.
 */
export interface DepictedAnswer {
  /** Null until the person answers. */
  depictedAs: DepictedAs | null;
  /** The person's own words; used with SOMETHING_ELSE only. */
  depictedWords: string;
}

export const UNANSWERED: DepictedAnswer = {
  depictedAs: null,
  depictedWords: "",
};

/** The server's own limit. */
export const MAX_DEPICTED_WORDS = 60;

export const DEPICTED_CHOICES: { value: DepictedAs; label: string }[] = [
  { value: "WOMAN", label: "Woman" },
  { value: "MAN", label: "Man" },
  { value: "SOMETHING_ELSE", label: "Something else" },
];

export const DISAGREES =
  "The short description says otherwise than the answer. The pictures follow the answer.";

/** Lower-case words, as the server splits them. */
function wordsIn(text: string): string[] {
  return text
    .toLowerCase()
    .replaceAll("\u2019", "'")
    .split(/[^\p{Alphabetic}\p{N}']+/u)
    .map((word) => word.replace(/^'+|'+$/g, ""));
}

/** Set when the description plainly says the opposite of the answer. */
export function disagreement(
  subject: string,
  { depictedAs }: DepictedAnswer,
): string | null {
  if (depictedAs !== "WOMAN" && depictedAs !== "MAN") return null;
  const words = wordsIn(subject);
  const says = (list: string[]) => list.some((word) => words.includes(word));
  const [own, other] =
    depictedAs === "WOMAN"
      ? [wordList.woman, wordList.man]
      : [wordList.man, wordList.woman];
  return !says(own) && says(other) ? DISAGREES : null;
}

/** The two fields of a request; nothing at all when unanswered, so that
 * what is saved stays. */
export function answerFields({ depictedAs, depictedWords }: DepictedAnswer): {
  depictedAs?: DepictedAs;
  depictedWords?: string | null;
} {
  if (depictedAs === null) return {};
  const own = depictedAs === "SOMETHING_ELSE" ? depictedWords.trim() : "";
  return { depictedAs, depictedWords: own || null };
}

export function sameAnswer(a: DepictedAnswer, b: DepictedAnswer): boolean {
  const [x, y] = [answerFields(a), answerFields(b)];
  return x.depictedAs === y.depictedAs && x.depictedWords === y.depictedWords;
}
