import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { MadePictures } from "../CaseMadePictures";

describe("MadePictures", () => {
  it("links each picture and says what it was made for", () => {
    const html = renderToStaticMarkup(
      <MadePictures
        pictures={[
          {
            worldId: "w",
            targetKind: "actor",
            targetId: "t",
            assetId: "a1",
            url: "/api/actor-assets/a1",
            createdAt: "2026-12-29T10:00:00Z",
          },
        ]}
      />,
    );
    expect(html).toContain('href="/api/actor-assets/a1"');
    expect(html).toContain("Picture for a character");
  });

  it("says when there are none", () => {
    expect(renderToStaticMarkup(<MadePictures pictures={[]} />)).toContain(
      "No kept picture was made from it.",
    );
  });
});
