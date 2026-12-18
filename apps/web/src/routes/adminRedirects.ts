/**
 * Spec 115: the admin's old addresses, and the section each one's content
 * moved to. `/admin/configuration` and `/admin/instance` need more than a
 * fixed target and have routes of their own.
 */
export const ADMIN_REDIRECTS: ReadonlyArray<{ from: string; to: string }> = [
  { from: "/admin/welcome", to: "/admin" },
  { from: "/admin/settings", to: "/admin" },
  { from: "/admin/analytics", to: "/admin" },
  { from: "/admin/readiness", to: "/admin#readiness" },
  { from: "/admin/oauth", to: "/admin/sign-in" },
  { from: "/admin/system", to: "/admin/sign-in" },
  { from: "/admin/security", to: "/admin/sign-in" },
  { from: "/admin/access", to: "/admin/sign-in" },
];
