import { lazy } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ConnectionCard } from "./ConnectionCard";
import type { ConnectionKind } from "./kinds";

/**
 * Spec 125 US6 (FR-040): a kind is shareable by its declaration alone. The
 * card shows the share control for a kind that declares `shareable`, and
 * none for one that does not, whatever the kind is.
 */
function kind(shareable: boolean): ConnectionKind {
  return {
    anchor: "test-echo",
    title: "Test echo",
    description: "A kind made up for this test.",
    group: "accounts",
    holds: [{ kind: "identifier", what: "nothing at all" }],
    ...(shareable ? { shareable: { kind: "LOCAL_AI" as const } } : {}),
    Section: lazy(() => Promise.resolve({ default: () => null })),
  } as unknown as ConnectionKind;
}

function render(k: ConnectionKind, sharingOn: boolean): string {
  return renderToStaticMarkup(
    <ConnectionCard
      kind={k}
      status={null}
      onReport={() => undefined}
      sharingOn={sharingOn}
    />,
  );
}

describe("ConnectionCard share control", () => {
  it("is shown for a kind that declares itself shareable", () => {
    const html = render(kind(true), true);
    expect(html).toContain('data-testid="connections-shareable-test-echo"');
  });

  it("is never shown for a kind that does not", () => {
    expect(render(kind(false), true)).not.toContain("connections-shareable");
  });

  it("is not shown while sharing is switched off", () => {
    expect(render(kind(true), false)).not.toContain("connections-shareable");
  });
});
