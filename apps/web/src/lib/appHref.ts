/**
 * A path in this app as a link that leaves React Router: a new tab, an
 * `<a target="_blank">`. Router links already carry the basename; these do
 * not, so in the demo (served under `/demo/`) a bare `/world/...` would open
 * the site's own world route instead of the demo's.
 */
export function appHref(path: string): string {
  return `${import.meta.env.BASE_URL.replace(/\/$/, "")}${path}`;
}

/**
 * The other way: an address as a link carries it, as the route `navigate`
 * wants. The router puts the basename back, so one left on would be there
 * twice (`/demo/demo/world/...`).
 */
export function routeOf(href: string): string {
  const base = import.meta.env.BASE_URL.replace(/\/$/, "");
  if (href === base) return "/";
  return base && href.startsWith(`${base}/`) ? href.slice(base.length) : href;
}
