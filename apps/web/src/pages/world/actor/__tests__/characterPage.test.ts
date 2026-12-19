import { describe, expect, it } from "vitest";
import { characterPageOffers, characterPath } from "../characterPage";

/** Spec 120 FR-001 to FR-003, FR-008, FR-014, FR-017. */
describe("characterPageOffers", () => {
  it("offers a viewer no mode control, no inputs and no upload", () => {
    for (const mode of ["view", "edit"] as const) {
      expect(
        characterPageOffers({ mode, permission: "VIEWER", isGm: false }),
      ).toEqual({
        modeSwitch: false,
        editable: false,
        sheetPanel: false,
        gmPanel: false,
        delete: false,
      });
    }
  });

  it("offers the holder (Editor by claim) both modes, and the upload in edit only", () => {
    const view = characterPageOffers({
      mode: "view",
      permission: "EDITOR",
      isGm: false,
    });
    expect(view.modeSwitch).toBe(true);
    expect(view.editable).toBe(false);
    expect(view.sheetPanel).toBe(false);
    expect(view.gmPanel).toBe(false);
    const edit = characterPageOffers({
      mode: "edit",
      permission: "EDITOR",
      isGm: false,
    });
    expect(edit.editable).toBe(true);
    expect(edit.sheetPanel).toBe(true);
  });

  it("gives the Game Master the table panel in both modes, and delete in view", () => {
    const view = characterPageOffers({
      mode: "view",
      permission: "OWNER",
      isGm: true,
    });
    expect(view.gmPanel).toBe(true);
    expect(view.delete).toBe(true);
    const edit = characterPageOffers({
      mode: "edit",
      permission: "OWNER",
      isGm: true,
    });
    expect(edit.gmPanel).toBe(true);
    expect(edit.delete).toBe(false);
    expect(edit.sheetPanel).toBe(true);
  });
});

describe("characterPath", () => {
  it("keeps the Players screen as where the page was opened from", () => {
    expect(characterPath("w", "a", "edit", true)).toBe(
      "/world/w/actor/a/edit?from=players",
    );
    expect(characterPath("w", "a", "view", false)).toBe(
      "/world/w/actor/a/view",
    );
  });
});
