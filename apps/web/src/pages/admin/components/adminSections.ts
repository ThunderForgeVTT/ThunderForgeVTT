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
  /** The section's id in the admin stream, and the server's section id. */
  id: string;
  label: string;
  description: string;
  /** The canonical path. Aliases redirect here; nothing links to them. */
  to: string;
  icon: FantasyIconName;
  testId: string;
  /**
   * Shown only when it has something in it: `other` collects settings whose
   * group no section claims yet, and is empty on a current build.
   */
  conditional?: boolean;
}

/**
 * Spec 115 (contracts/admin-routes.md): one section per job. Which of them a
 * feature owns, and so hides while it is off, comes from the server's feature
 * cards (`adminFeatures`), never from this list (FR-013).
 */
const section = (
  id: string,
  label: string,
  description: string,
  icon: FantasyIconName,
  extra: Partial<AdminSection> = {},
): AdminSection => ({
  id,
  label,
  description,
  to: id === "overview" ? "/admin" : `/admin/${id}`,
  icon,
  testId: `admin-nav-${id}`,
  ...extra,
});

export const ADMIN_SECTIONS: readonly AdminSection[] = [
  section("overview", "Overview", "What needs you, health, and usage", "scene"),
  section("features", "Features", "Turn features on and off", "spark"),
  section(
    "identity",
    "Instance identity",
    "Who runs this instance and how to reach them",
    "crown",
  ),
  section(
    "sign-in",
    "Sign-in & access",
    "Who may sign in, with what, and how",
    "shield",
  ),
  section(
    "mail",
    "Mail",
    "Delivery settings, a test message, and the outbox",
    "rune",
  ),
  section(
    "storage",
    "File storage",
    "Where files live and how much disk they use",
    "inventory",
  ),
  section(
    "image-generation",
    "Image generation",
    "Limits, providers and generated pictures",
    "wand",
  ),
  section(
    "assistants",
    "AI assistants",
    "What assistants wrote, per account",
    "spells",
  ),
  section(
    "discord",
    "Discord",
    "The Discord companion, its servers, and linking accounts",
    "connections",
  ),
  section(
    "legal",
    "Legal & notices",
    "Notices, policies, and enquiries to answer",
    "quill",
  ),
  section(
    "moderation",
    "Moderation",
    "Takedown cases and repeat-infringer flags",
    "quill",
  ),
  section(
    "play-pauses",
    "Play pauses",
    "Pause a world's live play, and the pauses in force",
    "shield",
  ),
  section(
    "integrations",
    "Integrations",
    "GitHub applications and the system manifest",
    "link",
  ),
  section(
    "telemetry",
    "Telemetry",
    "What this instance sends, and where",
    "compass",
  ),
  section(
    "all-settings",
    "All settings",
    "Every setting, its source and its history",
    "settings",
  ),
  section(
    "other",
    "Other settings",
    "Settings no section claims yet",
    "settings",
    {
      conditional: true,
    },
  ),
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
