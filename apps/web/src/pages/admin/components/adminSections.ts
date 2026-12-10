import type { FantasyIconName } from "@thunderforge/ui/fantasy-icon/FantasyIcon.tsx";

/**
 * Spec 031 (FR-032): the admin area's sections, in one list.
 *
 * The routes already existed — `AppRoutes.tsx` mounts each of these paths,
 * plus a handful of aliases that redirect into them — but nothing on the
 * screen said so. A playtest found the admin area reachable only by typing
 * URLs, and the one "Sections" card that did exist was rendered by the
 * settings page alone, so moderation was a dead end you could enter and
 * not leave.
 *
 * Declared as data rather than as markup so both the nav and its test can
 * read the same list, and so adding a section is one entry rather than an
 * edit in three files.
 */
export interface AdminSection {
  /** The section's id in the admin stream. */
  id: string;
  label: string;
  description: string;
  /** The canonical path. Aliases redirect here; nothing links to them. */
  to: string;
  icon: FantasyIconName;
  testId: string;
}

export const ADMIN_SECTIONS: readonly AdminSection[] = [
  {
    id: "overview",
    label: "Overview",
    description: "System analytics and live counts",
    to: "/admin",
    icon: "scene",
    testId: "admin-nav-overview",
  },
  {
    id: "configuration",
    label: "Configuration",
    description: "OAuth providers and manifest editing",
    to: "/admin/configuration",
    icon: "wand",
    testId: "admin-nav-configuration",
  },
  /* Spec 040 US3/US6/US4: the three operator-facing halves of instance
     setup. They are separate sections rather than three more cards under
     Configuration because they answer different questions — what is set, what
     that lets the instance do, and whether mail actually leaves the building —
     and because a person sent here to fix a copyright-notice address should
     not have to scroll past OAuth to find it. */
  {
    id: "instance",
    label: "Instance",
    description: "Every setting, where it came from, and who changed it",
    to: "/admin/instance",
    icon: "settings",
    testId: "admin-nav-instance",
  },
  {
    id: "readiness",
    label: "Readiness",
    description: "What this instance can and cannot do yet",
    to: "/admin/readiness",
    icon: "compass",
    testId: "admin-nav-readiness",
  },
  {
    id: "mail",
    label: "Mail",
    description: "Delivery settings, a test message, and the outbox",
    to: "/admin/mail",
    icon: "rune",
    testId: "admin-nav-mail",
  },
  {
    id: "storage",
    label: "Storage",
    description: "Disk posture and persisted footprint",
    to: "/admin/storage",
    icon: "inventory",
    testId: "admin-nav-storage",
  },
  {
    id: "security",
    label: "Security",
    description: "2FA enforcement and bootstrap record",
    to: "/admin/security",
    icon: "shield",
    testId: "admin-nav-security",
  },
  {
    id: "access",
    label: "Access",
    description: "Who may create an account, and invitations",
    to: "/admin/access",
    icon: "shield",
    testId: "admin-nav-access",
  },
  {
    id: "legal",
    label: "Legal",
    description: "Terms disputes and privacy requests",
    to: "/admin/legal",
    icon: "quill",
    testId: "admin-nav-legal",
  },
  {
    id: "moderation",
    label: "Moderation",
    description: "Takedown cases and repeat-infringer flags",
    to: "/admin/moderation",
    icon: "quill",
    testId: "admin-nav-moderation",
  },
  /* Spec 051: pausing a world's play. Its own section rather than a card under
     Moderation because it acts on a live table, not on content, and an
     operator reaching for it may have seconds rather than a case to read. */
  {
    id: "play-pauses",
    label: "Play pauses",
    description: "Pause a world's live play, and the pauses in force",
    to: "/admin/play-pauses",
    icon: "shield",
    testId: "admin-nav-play-pauses",
  },
];

/**
 * The section a path is currently in, or `null` for a path outside the
 * admin area.
 *
 * Exact matching, deliberately: `/admin` is a prefix of every other admin
 * path, so a `startsWith` test would light up Overview on every screen and
 * the nav would never show where you actually are. The redirect aliases
 * (`/admin/settings`, `/admin/analytics`, …) never render, so they need no
 * entry here.
 */
export function adminSectionForPath(pathname: string): AdminSection | null {
  return ADMIN_SECTIONS.find((section) => section.to === pathname) ?? null;
}
