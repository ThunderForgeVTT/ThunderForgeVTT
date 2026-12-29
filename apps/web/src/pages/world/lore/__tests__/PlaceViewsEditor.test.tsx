import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlaceView } from "@/api/pictureReferences";
import { PlaceViewsEditor } from "../PlaceViewsEditor";

/** Spec 129 T045: what the views editor shows. */
const page = vi.hoisted(() => ({
  views: [] as unknown[],
  on: true,
  words: [] as unknown[],
}));

vi.mock("@/hooks/useFeatureFlag", () => ({ useFeatureFlag: () => page.on }));
vi.mock("@/hooks/usePictureReferences", () => ({
  usePlaceViews: () => ({ views: page.views, error: null }),
}));
vi.mock("@/components/images/GenerateImageButton", () => ({
  GenerateImageButton: (props: { label: string; words: string }) => {
    page.words.push(props.words);
    return <button type="button">{props.label}</button>;
  },
}));

const view = (id: string, more: Partial<PlaceView> = {}): PlaceView => ({
  id,
  name: `the ${id}`,
  words: "",
  picture: null,
  ...more,
});

function editor(views: PlaceView[]): string {
  page.views = views;
  return renderToStaticMarkup(
    <PlaceViewsEditor worldId="world-1" entryId="entry-1" />,
  );
}

/** The opening tag of each control with this test id. */
const tags = (html: string, id: string): string[] =>
  html.match(new RegExp(`<[^>]*data-testid="${id}"[^>]*>`, "g")) ?? [];

const disabled = (tag: string) => / disabled=""/.test(tag);

describe("PlaceViewsEditor", () => {
  beforeEach(() => {
    page.on = true;
    page.words = [];
  });

  it("shows nothing while the switch is off", () => {
    page.on = false;
    expect(editor([view("gate")])).toBe("");
  });

  it("shows each view's picture, or that it has none", () => {
    const html = editor([
      view("gate", {
        words: "an iron gate",
        picture: {
          versionId: "v",
          version: 1,
          url: "/api/picture-references/v",
          width: 10,
          height: 10,
        },
      }),
      view("yard"),
    ]);
    expect(html).toContain('alt="the gate"');
    expect(html).toContain("Replace picture of the gate");
    expect(html).toContain("Upload picture of the yard");
    expect(tags(html, "place-view-none")).toHaveLength(1);
    expect(page.words).toEqual(["an iron gate", ""]);
  });

  it("cannot move the first up nor the last down", () => {
    const html = editor([view("gate"), view("yard"), view("well")]);
    expect(tags(html, "place-view-up").map(disabled)).toEqual([
      true,
      false,
      false,
    ]);
    expect(tags(html, "place-view-down").map(disabled)).toEqual([
      false,
      false,
      true,
    ]);
  });

  it("says the limit at twelve, and takes no more", () => {
    const some = Array.from({ length: 11 }, (_, i) => view(`v${i}`));
    expect(editor(some)).not.toContain("place-views-full");
    const html = editor([...some, view("last")]);
    expect(html).toContain("A place can have 12 views");
    expect(disabled(tags(html, "place-view-new")[0])).toBe(true);
  });
});
