import type { DropdownItem } from "@thunderforge/ui/dropdown/Dropdown.tsx";
import { DEMO_LINK } from "@/components/navigation/siteLinks";

/** The Connections page (spec 114). */
export const CONNECTIONS_PATH = "/settings/connections";

export interface UserMenuInput {
  isAuthenticated: boolean;
  isAdmin: boolean;
  /** This is the demo build: nobody signed in, so nothing to sign out of. */
  inDemo: boolean;
  /** The instance offers the demo (`feature.demo`). */
  demoOffered: boolean;
  navigate: (to: string) => void;
  /** A page load, not a route: the demo is a second client. */
  assign: (href: string) => void;
  signOut: () => void;
}

/**
 * The header's Menu, top right (`AppHeader`), as a list so its order is
 * testable without a browser.
 *
 * Signed in: the welcome hall (or the admin command center), the world
 * archive, Connections, Your account, the demo where offered, and Sign out.
 * Connections sits directly above Your account (spec 114, owner decision
 * 2026-12-17). The demo build has neither Connections nor Sign out. Signed
 * out, only the demo, where offered.
 */
export function userMenuItems(input: UserMenuInput): DropdownItem[] {
  const demoItems: DropdownItem[] = input.demoOffered
    ? [
        {
          label: DEMO_LINK.label,
          icon: "spark",
          onSelect: () => input.assign(DEMO_LINK.to),
        },
      ]
    : [];
  if (!input.isAuthenticated) return demoItems;

  return [
    {
      label: input.isAdmin ? "Open admin command center" : "Open welcome hall",
      icon: input.isAdmin ? "crown" : "scene",
      onSelect: () => input.navigate(input.isAdmin ? "/admin" : "/welcome"),
    },
    {
      label: "World archive",
      icon: "worlds",
      onSelect: () => input.navigate("/worlds"),
    },
    // The demo has no account to connect anything to (spec 114 FR-001).
    ...(input.inDemo
      ? []
      : [
          {
            label: "Connections",
            icon: "connections" as const,
            onSelect: () => input.navigate(CONNECTIONS_PATH),
          },
        ]),
    {
      label: "Your account",
      icon: "settings",
      onSelect: () => input.navigate("/settings/account"),
    },
    ...demoItems,
    // Spec 074 FR-013: the demo visitor never signed in, so there is no
    // session to end.
    ...(input.inDemo
      ? []
      : [
          {
            label: "Sign out",
            icon: "arrow-left" as const,
            onSelect: input.signOut,
          },
        ]),
  ];
}
