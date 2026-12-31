import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import { Gallery, type GalleryProps, type GallerySection } from "../Gallery";

interface Thing {
  id: string;
  name: string;
}
const osk = { id: "osk", name: "Osk" };
const bram = { id: "bram", name: "Bram" };

const section = (
  over: Partial<GallerySection<Thing>> = {},
): GallerySection<Thing> => ({
  key: "pcs",
  title: "Player characters",
  shape: "card",
  groups: [{ key: "all", items: [bram] }],
  ...over,
});

const html = (over: Partial<GalleryProps<Thing>> = {}) =>
  renderToStaticMarkup(
    <MemoryRouter>
      <Gallery<Thing>
        label="Actors"
        sections={[section()]}
        entry={(it) => ({
          id: it.id,
          title: it.name,
          href: `/actor/${it.id}`,
          portrait: `/p/${it.id}.png`,
          summary: "Level 3",
        })}
        view="grid"
        portraits
        columns={[{ key: "x", label: "Class", cell: (it) => `c-${it.id}` }]}
        empty={<p>Nothing here</p>}
        {...over}
      />
    </MemoryRouter>,
  );

describe("Gallery", () => {
  it("links each name to its page and announces one link, not two", () => {
    const out = html();
    expect(out).toContain('href="/actor/bram"');
    expect(out.match(/<a /g)).toHaveLength(2);
    expect(
      out.match(/aria-hidden="true"[^>]*href|<a[^>]*aria-hidden/g),
    ).toHaveLength(1);
  });

  it.each(["grid", "table"] as const)(
    "leaves no picture and no gap when portraits are hidden (%s)",
    (view) => {
      expect(html({ view })).toContain("<img");
      const hidden = html({ view, portraits: false });
      expect(hidden).not.toContain("<img");
      expect(hidden).not.toContain('tabindex="-1"');
    },
  );

  it("leaves out empty sections and groups", () => {
    const out = html({
      sections: [
        section({ groups: [{ key: "none", label: "Nobody", items: [] }] }),
        section({
          key: "npcs",
          title: "NPCs",
          shape: "row",
          groups: [
            { key: "giant", label: "Giant", items: [osk] },
            { key: "elf", label: "Elf", items: [] },
          ],
        }),
      ],
    });
    expect(out).not.toContain("Player characters");
    expect(out).not.toContain("Elf");
    expect(out).toContain("Giant");
  });

  it("shows the empty state only when nothing is left", () => {
    expect(html({ sections: [section({ groups: [] })] })).toBe(
      "<p>Nothing here</p>",
    );
    expect(html()).not.toContain("Nothing here");
  });

  it("puts the same facts in columns in the table", () => {
    const out = html({ view: "table" });
    expect(out).toContain("<table");
    expect(out).toContain("c-bram");
    expect(out).toMatch(/<th scope="row"/);
  });

  it("leaves a column out of a section where nothing has it", () => {
    const columns = [
      {
        key: "x",
        label: "Class",
        cell: (it: Thing) => it.name,
        empty: (it: Thing) => it.id === "osk",
      },
    ];
    const groups = (...items: Thing[]) => [{ key: "all", items }];
    const table = (items: Thing[]) =>
      html({
        view: "table",
        columns,
        sections: [section({ groups: groups(...items) })],
      });
    expect(table([osk])).not.toContain("Class");
    expect(table([osk, bram])).toContain("Class");
  });

  it.each(["grid", "table"] as const)(
    "offers a named tick box only while selecting (%s)",
    (view) => {
      expect(html({ view })).not.toContain("Select Bram");
      const out = html({
        view,
        selection: { selected: new Set(["bram"]), onToggle: () => {} },
      });
      expect(out).toContain('aria-label="Select Bram"');
      expect(out).toContain('aria-checked="true"');
    },
  );
});
