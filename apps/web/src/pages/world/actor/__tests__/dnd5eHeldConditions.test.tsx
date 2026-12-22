import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import HeldConditions from "../../../../../../../packs/systems/dnd5e/web/src/sheet/HeldConditions.tsx";

/**
 * Spec 126 T034: the 5e sheet shows the conditions its character holds, with
 * a level and what each holds by. The host hands them in; the sheet fetches
 * nothing for it.
 */
describe("the 5e sheet's held conditions", () => {
  it("shows each condition with its level and source", () => {
    const html = renderToStaticMarkup(
      <HeldConditions
        conditions={[
          { id: "exhaustion", name: "Exhaustion", level: 2, impliedBy: [] },
          {
            id: "incapacitated",
            name: "Incapacitated",
            level: null,
            impliedBy: ["Paralyzed"],
          },
        ]}
      />,
    );
    expect(html).toContain('data-testid="dnd5e-held-conditions"');
    expect(html).toContain('data-condition="exhaustion"');
    expect(html).toContain("Exhaustion");
    expect(html).toContain("level 2");
    expect(html).toContain("Incapacitated");
    expect(html).toContain("from Paralyzed");
  });

  it("draws nothing for a character under no condition", () => {
    expect(renderToStaticMarkup(<HeldConditions conditions={[]} />)).toBe("");
    expect(renderToStaticMarkup(<HeldConditions />)).toBe("");
  });
});
