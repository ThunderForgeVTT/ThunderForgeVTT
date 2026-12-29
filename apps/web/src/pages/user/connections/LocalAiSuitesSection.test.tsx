import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalAiKey, ReferenceSupport } from "@/api/imageGeneration";
import { LocalAiSuitesSection } from "./LocalAiSuitesSection";

/**
 * Spec 129 US5 (FR-042): a generator's card says whether it can paint from
 * reference pictures, only while consistent pictures are switched on.
 */
const page = vi.hoisted(() => ({ on: true, keys: [] as unknown[] }));

vi.mock("@/hooks/useFeatureFlag", () => ({
  useFeatureFlag: (key: string) =>
    key === "feature.picture_references" && page.on,
}));
vi.mock("@/hooks/useLocalAiKeys", () => ({
  useLocalAiKeys: () => ({
    keys: page.keys,
    error: null,
    refetch: vi.fn(),
    create: vi.fn(),
    revoke: vi.fn(),
  }),
}));

function card(references: ReferenceSupport | null): string {
  const key: LocalAiKey = {
    id: "key-1",
    name: "Desk",
    connected: true,
    lastSeenAt: null,
    reportedModelLabel: "FLUX.2 [klein] 4B",
    reportedVersion: null,
    reportedNegativePrompt: "IGNORED",
    references,
    createdAt: "2026-12-29T00:00:00Z",
    ownerName: null,
  };
  page.keys = [key];
  return renderToStaticMarkup(<LocalAiSuitesSection />);
}

describe("LocalAiSuitesSection reference pictures", () => {
  beforeEach(() => {
    page.on = true;
  });

  it("says a generator can paint from them", () => {
    expect(card("SUPPORTED")).toContain("Can paint from reference pictures");
  });

  it("says a generator can't, or hasn't said", () => {
    expect(card("UNSUPPORTED")).toContain("t paint from reference pictures");
    expect(card("UNSUPPORTED")).not.toContain("Can paint from");
    expect(card("UNKNOWN")).toContain("Has not said whether it can paint");
    expect(card("UNKNOWN")).not.toContain("Can paint from");
  });

  it("says nothing before the generator has said hello", () => {
    expect(card(null)).not.toContain("local-ai-key-references");
  });

  it("says nothing while consistent pictures are switched off", () => {
    page.on = false;
    const html = card("SUPPORTED");
    expect(html).toContain("Desk");
    expect(html).not.toContain("local-ai-key-references");
  });
});
