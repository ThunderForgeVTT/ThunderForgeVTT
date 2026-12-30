import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { ReferencePicker } from "./ReferencePicker";
import { paintedFromText } from "@thunderforge/ui/generated-image-mark-text.ts";
import {
  addable,
  cannotPaintReason,
  hiddenNotice,
  withView,
  type ReferenceSubject,
} from "./referenceChoice";

/** Spec 129 T038 (FR-011, FR-013): what the Generate dialog paints from. */

const sheet = {
  kind: "SHEET" as const,
  id: "actor-1",
  name: "Maren",
  picture: {
    versionId: "v-2",
    version: 2,
    url: "/api/picture-references/v-2",
    width: 1024,
    height: 768,
  },
};

describe("ReferencePicker", () => {
  it("names each picture and lets it be turned off", () => {
    const html = renderToStaticMarkup(
      <ReferencePicker references={[sheet]} onChange={vi.fn()} />,
    );
    expect(html).toContain("Painted from");
    expect(html).toContain("Maren");
    expect(html).toContain("/api/picture-references/v-2");
    expect(html).toContain("Don&#x27;t paint from Maren");
  });

  it("says nothing when there is nothing to paint from", () => {
    expect(
      renderToStaticMarkup(
        <ReferencePicker references={[]} onChange={vi.fn()} />,
      ),
    ).toBe("");
  });
});

describe("the view of a place", () => {
  const gate = { ...sheet, kind: "VIEW" as const, id: "gate", name: "Gate" };
  const yard = { ...gate, id: "yard", name: "Yard" };

  it("is chosen among several, and not offered when there is one", () => {
    const html = (views: (typeof gate)[]) =>
      renderToStaticMarkup(
        <ReferencePicker
          references={[gate]}
          views={views}
          onChange={vi.fn()}
        />,
      );
    expect(html([gate])).not.toContain("reference-view-choice");
    expect(html([gate, yard])).toContain("reference-view-choice");
  });

  it("takes the other's place, and leaves the characters where they are", () => {
    expect(withView([gate, sheet], yard)).toEqual([yard, sheet]);
    expect(withView([gate, sheet], null)).toEqual([sheet]);
    expect(withView([sheet], yard)).toEqual([sheet, yard]);
    expect(withView([sheet], null)).toEqual([sheet]);
  });
});

describe("cannotPaintReason", () => {
  it("lets a generator that can, and a picture from words alone, through", () => {
    expect(cannotPaintReason("SUPPORTED", true)).toBeNull();
    for (const support of ["UNSUPPORTED", "UNKNOWN", null] as const)
      expect(cannotPaintReason(support, false)).toBeNull();
  });

  it("stops one that can't, and one that hasn't said", () => {
    expect(cannotPaintReason("UNSUPPORTED", true)).toContain("cannot paint");
    expect(cannotPaintReason("UNKNOWN", true)).toContain("has not said");
    expect(cannotPaintReason(null, true)).toContain("has not said");
  });
});

describe("other characters and places (US3)", () => {
  const who = (id: string): ReferenceSubject => ({
    kind: "SHEET",
    id,
    name: id,
    drawAt: `/world/w/actor/${id}/edit`,
  });
  const keep: ReferenceSubject = { ...who("keep"), kind: "VIEW" };
  const drawn = (id: string) => ({ ...sheet, id, name: id });
  const all = [who("a"), who("b"), who("c"), who("d"), keep];
  const ids = (found: ReferenceSubject[]) => found.map((s) => s.id);

  it("offers nobody twice, no fourth character, and places always", () => {
    expect(ids(addable(all, []))).toEqual(["a", "b", "c", "d", "keep"]);
    expect(ids(addable(all, [drawn("b")]))).toEqual(["a", "c", "d", "keep"]);
    expect(ids(addable(all, ["a", "b", "c"].map(drawn)))).toEqual(["keep"]);
  });

  it("says the limit once three are chosen", () => {
    const html = (chosen: string[]) =>
      renderToStaticMarkup(
        <ReferencePicker
          references={chosen.map(drawn)}
          subjects={all}
          picturesOf={vi.fn()}
          onChange={vi.fn()}
        />,
      );
    expect(html(["a", "b"])).not.toContain("at most");
    expect(html(["a", "b", "c"])).toContain("3 characters at most");
    // Offered even when nothing is painted from yet.
    expect(html([])).toContain("Add a character or place");
  });
});

describe("what a picture was painted from (FR-023, FR-030)", () => {
  const used = {
    position: 1,
    kind: "SHEET" as const,
    version: 2,
    removed: true,
    name: "Ser Anwen",
    id: "a",
  };
  const unknown = {
    position: 2,
    kind: null,
    version: null,
    removed: false,
    name: null,
    id: null,
  };

  it("names each one, or says only that one was used", () => {
    expect(paintedFromText([])).toBeNull();
    expect(paintedFromText([used])).toBe(
      "Ser Anwen, sheet version 2 (since removed)",
    );
    expect(paintedFromText([unknown])).toBe("A reference picture was used");
    expect(paintedFromText([used, unknown])).toBe(
      "Ser Anwen, sheet version 2 (since removed); one other",
    );
  });

  it("names the hidden one only when there is no doubt which it is", () => {
    expect(hiddenNotice([used])).toContain("Players can't see Ser Anwen yet");
    expect(hiddenNotice([used, unknown])).not.toContain("Ser Anwen");
  });
});
