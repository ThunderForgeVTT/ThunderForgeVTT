import { describe, expect, it } from "vitest";
import { leftOutText } from "../generated-image-mark-text";

describe("leftOutText (spec 116 FR-015)", () => {
  it("marks leave-out text the model did not use", () => {
    expect(
      leftOutText({ negativePrompt: "beard", negativePromptUsed: false }),
    ).toBe("beard (not used by this model)");
  });

  it("shows used or unknown text as it was asked, and nothing when empty", () => {
    expect(
      leftOutText({ negativePrompt: "beard", negativePromptUsed: true }),
    ).toBe("beard");
    expect(
      leftOutText({ negativePrompt: "beard", negativePromptUsed: null }),
    ).toBe("beard");
    expect(leftOutText({ negativePrompt: "beard" })).toBe("beard");
    expect(leftOutText({ negativePrompt: "", negativePromptUsed: false })).toBe(
      null,
    );
  });
});
