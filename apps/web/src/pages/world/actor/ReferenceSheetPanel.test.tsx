import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ActorReferenceSheet } from "@/api/pictureReferences";
import { ReferenceSheetPanel } from "./ReferenceSheetPanel";

/** Spec 129 T037: what the reference sheet panel shows. */
const page = vi.hoisted(() => ({
  sheet: null as unknown,
  error: null as string | null,
  drawing: null as unknown,
}));

vi.mock("@/hooks/usePictureReferences", () => ({
  useActorReferenceSheet: () => ({
    sheet: page.sheet,
    error: page.error,
    refetch: vi.fn(),
    describe: vi.fn(),
    upload: vi.fn(),
    remove: vi.fn(),
  }),
}));
vi.mock("@/components/images/GenerateImageButton", () => ({
  GenerateImageButton: (props: { label: string; sheet: unknown }) => {
    page.drawing = props.sheet;
    return <button type="button">{props.label}</button>;
  },
}));

function panel(sheet: Partial<ActorReferenceSheet> | null): string {
  page.sheet = sheet && {
    actorId: "actor-1",
    subject: null,
    depictedAs: null,
    depictedWords: null,
    picture: null,
    suggestedWords: "",
    hasPortrait: false,
    ...sheet,
  };
  return renderToStaticMarkup(
    <ReferenceSheetPanel
      worldId="world-1"
      actorId="actor-1"
      ofActor=" for Maren"
      portrait={null}
    />,
  );
}

describe("ReferenceSheetPanel", () => {
  beforeEach(() => {
    page.error = null;
    page.drawing = null;
  });

  it("offers Draw and Upload, and no Remove, before there is a sheet", () => {
    const html = panel({});
    expect(html).toContain("No reference sheet yet.");
    expect(html).toContain("Draw");
    expect(html).toContain("Upload reference sheet for Maren");
    expect(html).not.toContain("reference-sheet-remove");
    expect(html).not.toContain("reference-sheet-subject-save");
  });

  it("fills the drawing in from the last portrait (FR-006)", () => {
    panel({ suggestedWords: "a scar over one brow", hasPortrait: true });
    expect(page.drawing).toEqual({
      subject: "",
      answer: { depictedAs: null, depictedWords: "" },
      words: "a scar over one brow",
      hasPortrait: true,
    });
  });

  it("shows the approved version and lets it be replaced or removed", () => {
    const html = panel({
      subject: "a tall woman in dented plate",
      picture: {
        versionId: "v-3",
        version: 3,
        url: "/api/picture-references/v-3",
        width: 1024,
        height: 768,
      },
    });
    expect(html).toContain("/api/picture-references/v-3");
    expect(html).toContain("Version 3");
    expect(html).toContain("a tall woman in dented plate");
    expect(html).toContain("Replace reference sheet for Maren");
    expect(html).toContain("Remove reference sheet for Maren");
  });

  it("asks for the answer an older sheet has none of (spec 131)", () => {
    const picture = {
      versionId: "v-1",
      version: 1,
      url: "/api/picture-references/v-1",
      width: 1024,
      height: 768,
    };
    const open = panel({ subject: "a tall red head", picture });
    expect(open).toContain("Not answered yet, so pictures may guess.");
    expect(open).not.toContain('checked=""');

    const answered = panel({
      subject: "a tall red head",
      picture,
      depictedAs: "SOMETHING_ELSE",
      depictedWords: "a brass construct",
    });
    expect(answered).not.toContain("Not answered yet");
    expect(answered).toContain('checked=""');
    expect(answered).toContain("a brass construct");
    expect(page.drawing).toMatchObject({
      subject: "a tall red head",
      answer: {
        depictedAs: "SOMETHING_ELSE",
        depictedWords: "a brass construct",
      },
    });
  });

  it("shows a refusal with a way to try again", () => {
    page.error = "You can't change this character's art.";
    const html = panel(null);
    expect(html).toContain("You can&#x27;t change this character&#x27;s art.");
    expect(html).toContain("Retry");
  });
});
