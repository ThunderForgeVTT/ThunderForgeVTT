import { describe, expect, it } from "vitest";
import { generateOffer } from "./generateOffer";

const available = { available: true };
const unavailable = { available: false };

describe("generateOffer (spec 114 FR-018)", () => {
  it("offers no button while image generation is off", () => {
    expect(
      generateOffer({ flagOn: false, status: available, dialogOpen: false }),
    ).toEqual({ button: false, dialog: false });
  });

  it("offers no button until the status is known", () => {
    expect(
      generateOffer({ flagOn: true, status: null, dialogOpen: false }).button,
    ).toBe(false);
  });

  it("offers no button, not a disabled one, while no suite is connected", () => {
    expect(
      generateOffer({ flagOn: true, status: unavailable, dialogOpen: false }),
    ).toEqual({ button: false, dialog: false });
  });

  it("offers the button once every prerequisite holds", () => {
    expect(
      generateOffer({ flagOn: true, status: available, dialogOpen: false }),
    ).toEqual({ button: true, dialog: false });
  });

  it("keeps an open dialog when the suite drops", () => {
    expect(
      generateOffer({ flagOn: true, status: unavailable, dialogOpen: true }),
    ).toEqual({ button: false, dialog: true });
    expect(
      generateOffer({ flagOn: true, status: null, dialogOpen: true }).dialog,
    ).toBe(true);
  });
});
