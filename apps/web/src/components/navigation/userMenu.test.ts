import { describe, expect, it, vi } from "vitest";
import { DEMO_LINK } from "./siteLinks";
import { CONNECTIONS_PATH, userMenuItems } from "./userMenu";
import type { UserMenuInput } from "./userMenu";

function input(over: Partial<UserMenuInput> = {}): UserMenuInput {
  return {
    isAuthenticated: true,
    isAdmin: false,
    inDemo: false,
    demoOffered: false,
    navigate: vi.fn(),
    assign: vi.fn(),
    signOut: vi.fn(),
    ...over,
  };
}

const labels = (i: UserMenuInput) => userMenuItems(i).map((item) => item.label);

describe("userMenuItems (spec 114: Connections above Your account)", () => {
  it("puts Connections, with its icon, directly above Your account", () => {
    const items = userMenuItems(input());
    expect(items.map((item) => item.label)).toEqual([
      "Open welcome hall",
      "World archive",
      "Connections",
      "Your account",
      "Sign out",
    ]);
    const connections = items[2];
    expect(connections?.icon).toBe("connections");
  });

  it("opens the Connections page", () => {
    const menu = input();
    userMenuItems(menu)
      .find((item) => item.label === "Connections")
      ?.onSelect?.();
    expect(menu.navigate).toHaveBeenCalledWith(CONNECTIONS_PATH);
    expect(CONNECTIONS_PATH).toBe("/settings/connections");
  });

  it("keeps the same place for an administrator, and the demo after it", () => {
    const list = labels(input({ isAdmin: true, demoOffered: true }));
    expect(list[0]).toBe("Open admin command center");
    expect(list.indexOf("Connections") + 1).toBe(list.indexOf("Your account"));
    expect(list.slice(-2)).toEqual([DEMO_LINK.label, "Sign out"]);
  });

  it("offers no Connections to a visitor who is not signed in", () => {
    expect(labels(input({ isAuthenticated: false }))).toEqual([]);
    expect(
      labels(input({ isAuthenticated: false, demoOffered: true })),
    ).not.toContain("Connections");
  });

  it("offers neither Connections nor Sign out in the demo build", () => {
    const list = labels(input({ inDemo: true }));
    expect(list).not.toContain("Connections");
    expect(list).not.toContain("Sign out");
    expect(list).toContain("Your account");
  });
});
