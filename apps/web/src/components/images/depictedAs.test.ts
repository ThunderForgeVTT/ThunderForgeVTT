import { describe, expect, it } from "vitest";
import {
  answerFields,
  disagreement,
  DISAGREES,
  sameAnswer,
  UNANSWERED,
  type DepictedAnswer,
} from "./depictedAs";

const answer = (
  depictedAs: DepictedAnswer["depictedAs"],
  depictedWords = "",
): DepictedAnswer => ({ depictedAs, depictedWords });

describe("depictedAs", () => {
  it("points out a description that says the opposite, and nothing else", () => {
    expect(disagreement("A tall Woman.", answer("MAN"))).toBe(DISAGREES);
    expect(disagreement("a gentleman in grey", answer("WOMAN"))).toBe(
      DISAGREES,
    );
    for (const [subject, given] of [
      ["a tall woman", answer("WOMAN")],
      ["a tall red head", answer("MAN")],
      // Not a word of its own, and somebody else's.
      ["a womanly gait", answer("MAN")],
      ["the lady\u2019s knight", answer("MAN")],
      ["a man and a woman", answer("MAN")],
      ["a tall woman", answer("SOMETHING_ELSE", "a construct")],
      ["a tall woman", UNANSWERED],
    ] as const)
      expect(disagreement(subject, given), subject).toBeNull();
  });

  it("sends nothing when unanswered, and own words only with something else", () => {
    expect(answerFields(answer(null, "a construct"))).toEqual({});
    expect(answerFields(answer("MAN", "a construct"))).toEqual({
      depictedAs: "MAN",
      depictedWords: null,
    });
    expect(answerFields(answer("SOMETHING_ELSE", " a construct "))).toEqual({
      depictedAs: "SOMETHING_ELSE",
      depictedWords: "a construct",
    });
  });

  it("compares what would be sent", () => {
    expect(sameAnswer(answer("MAN", "x"), answer("MAN"))).toBe(true);
    expect(
      sameAnswer(answer("SOMETHING_ELSE", "x"), answer("SOMETHING_ELSE")),
    ).toBe(false);
    expect(sameAnswer(UNANSWERED, answer("WOMAN"))).toBe(false);
  });
});
