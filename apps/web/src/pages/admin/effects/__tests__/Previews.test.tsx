import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/legal/publishedOperatorValues", () => ({
  usePublishedOperatorValues: () => ({}),
}));

import { SettingPreview, SignInButtonPreview, hasPreview } from "../Previews";

describe("SettingPreview (spec 115 FR-025)", () => {
  it("previews what people see and nothing else", () => {
    expect(hasPreview("realm_name")).toBe(true);
    expect(hasPreview("legal.community_addendum")).toBe(true);
    expect(hasPreview("mail.host")).toBe(false);
  });

  it("draws legal prose through the legal renderer, paragraph by paragraph", () => {
    const html = renderToStaticMarkup(
      <SettingPreview
        settingKey="legal.community_addendum"
        value={"Be **kind**.\n\nNo spoilers."}
      />,
    );
    expect(html).toContain("<strong");
    expect(html.match(/<p /g)?.length).toBe(2);
  });

  it("shows nothing for an empty value", () => {
    expect(
      renderToStaticMarkup(<SettingPreview settingKey="realm_name" value="" />),
    ).toBe("");
  });

  it("draws a provider's button as the sign-in page does", () => {
    expect(
      renderToStaticMarkup(<SignInButtonPreview name="Guild SSO" />),
    ).toContain("Continue with Guild SSO");
  });
});
