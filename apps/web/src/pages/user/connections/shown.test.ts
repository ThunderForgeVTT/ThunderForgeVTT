import { lazy } from "react";
import { describe, expect, it } from "vitest";
import type { ConnectionGroup, ConnectionKind } from "./kinds";
import { shownGroups } from "./shown";

const Panel = lazy(() => Promise.resolve({ default: () => null }));

const kind = (
  anchor: string,
  group: ConnectionGroup["id"],
  flag: string,
): ConnectionKind => ({
  anchor,
  group,
  title: anchor,
  description: `${anchor}.`,
  holds: [{ kind: "identifier", what: "a name" }],
  flag,
  Section: Panel,
});

const GROUPS: readonly ConnectionGroup[] = [
  { id: "assistants", label: "Assistants", description: "a." },
  { id: "worker", label: "AI worker", description: "w." },
  { id: "accounts", label: "Accounts", description: "o." },
];

describe("shownGroups (spec 118 US9)", () => {
  it("shows a kind added to the registry in its group, and hides it with its flag off (SC-012)", () => {
    const registry = [
      kind("assistants", "assistants", "feature.a"),
      kind("elsewhere", "accounts", "feature.new"),
    ];
    const on = shownGroups(registry, GROUPS, {
      "feature.a": true,
      "feature.new": true,
    });
    expect(on.map((g) => [g.group.id, g.kinds.map((k) => k.anchor)])).toEqual([
      ["assistants", ["assistants"]],
      ["accounts", ["elsewhere"]],
    ]);

    const off = shownGroups(registry, GROUPS, {
      "feature.a": true,
      "feature.new": false,
    });
    expect(off.map((g) => g.group.id)).toEqual(["assistants"]);
  });

  it("draws no empty group, keeps registry order inside a group and the groups' order across them (FR-131)", () => {
    const registry = [
      kind("second", "accounts", "f"),
      kind("worker", "worker", "f"),
      kind("first", "accounts", "f"),
    ];
    const shown = shownGroups(registry, GROUPS, { f: true });
    expect(
      shown.map((g) => [g.group.id, g.kinds.map((k) => k.anchor)]),
    ).toEqual([
      ["worker", ["worker"]],
      ["accounts", ["second", "first"]],
    ]);
  });

  it("treats an unknown flag as off: nothing is shown before the flags are known", () => {
    expect(shownGroups([kind("x", "worker", "feature.x")], GROUPS, {})).toEqual(
      [],
    );
  });
});
