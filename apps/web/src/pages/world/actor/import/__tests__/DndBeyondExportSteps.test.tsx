import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DndBeyondExportSteps } from "../DndBeyondExportSteps";

// Spec 120 FR-032: the three steps D&D Beyond needs before its sheet PDF
// exists, in order, next to every D&D Beyond import.
describe("DndBeyondExportSteps", () => {
  it("names the anvil, What's Next and Export as PDF, in that order", () => {
    const html = renderToStaticMarkup(<DndBeyondExportSteps />);
    const anvil = html.indexOf("anvil icon");
    const next = html.indexOf("What&#x27;s Next");
    const pdf = html.indexOf("Export as PDF");
    const paste = html.indexOf("Paste the character&#x27;s link here.");
    expect(anvil).toBeGreaterThan(-1);
    expect(next).toBeGreaterThan(anvil);
    expect(pdf).toBeGreaterThan(next);
    expect(paste).toBeGreaterThan(pdf);
    expect(html).toContain("<ol");
  });

  it("tells a Game Master their own username reaches their campaign's characters", () => {
    const html = renderToStaticMarkup(<DndBeyondExportSteps />);
    expect(html).toContain("your D&amp;D Beyond username");
    expect(html).toContain("As Game Master");
    expect(html).toContain("campaign once its PDF has been exported");
  });

  it("points at the character's import where there is no link field", () => {
    const html = renderToStaticMarkup(<DndBeyondExportSteps where="import" />);
    expect(html).toContain("into its import in ThunderForge");
    expect(html).not.toContain("link here.");
  });
});
