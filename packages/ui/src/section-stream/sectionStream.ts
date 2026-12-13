/**
 * The decisions a section stream makes, apart from the DOM so they can be
 * tested on their own: which section a URL names, and which section the
 * reader is in.
 *
 * A section stream is one long page of sections that each keep their own
 * URL. `/admin/mail` and `/admin/storage` are the same page scrolled to two
 * places, and scrolling from one to the other rewrites the address to
 * match. So every bookmark and shared link still lands where it meant to.
 */

/** What the logic here needs to know about a section. */
export interface SectionAddress {
  id: string;
  /** The section's canonical URL: a path, optionally with a query. */
  href: string;
}

function splitHref(href: string): { path: string; params: URLSearchParams } {
  const at = href.indexOf("?");
  return at === -1
    ? { path: href, params: new URLSearchParams() }
    : {
        path: href.slice(0, at),
        params: new URLSearchParams(href.slice(at + 1)),
      };
}

/** A path with any trailing slash dropped, so `/admin/` is `/admin`. */
function normalizePath(path: string): string {
  return path.length > 1 && path.endsWith("/") ? path.slice(0, -1) : path;
}

/**
 * The section a location names, or `null` for one outside the stream.
 *
 * A section whose href carries a query (`/compendium?tab=lore`) matches only
 * when every one of those parameters is in the location, which is how several
 * sections share one path. Other parameters in the location are the
 * section's own business (the instance settings group, a search) and never
 * stop it matching. A path no query picks out lands on the first section with
 * that path, the way a page used to land on its first tab.
 */
export function sectionForLocation<T extends SectionAddress>(
  sections: readonly T[],
  pathname: string,
  search: string,
): T | null {
  const path = normalizePath(pathname);
  const params = new URLSearchParams(search);
  let firstOnPath: T | null = null;
  for (const section of sections) {
    const wanted = splitHref(section.href);
    if (normalizePath(wanted.path) !== path) {
      continue;
    }
    firstOnPath ??= section;
    let all = true;
    wanted.params.forEach((value, key) => {
      if (params.get(key) !== value) {
        all = false;
      }
    });
    if (all && [...wanted.params.keys()].length > 0) {
      return section;
    }
  }
  if (firstOnPath === null) {
    return null;
  }
  // The first section on the path, unless it is a query-picked one whose
  // query the location contradicts, which only means a parameter value no
  // section owns (`?tab=nonsense`): that still lands on the path's first.
  return firstOnPath;
}

/**
 * The index of the section being read: the last one whose top has risen to
 * `threshold` (a distance from the top of the viewport), or the first when
 * none has yet.
 *
 * `tops` are each section's top relative to the viewport, in order. No
 * special case for the end of the page: the stream leaves enough room after
 * its last section for that section's top to reach the threshold too.
 */
export function activeSectionIndex(
  tops: readonly number[],
  threshold: number,
): number {
  let active = 0;
  for (let index = 0; index < tops.length; index += 1) {
    if (tops[index] <= threshold) {
      active = index;
    } else {
      break;
    }
  }
  return active;
}

/**
 * The history entry a place belongs to. Every full page load starts on an
 * entry keyed "default", so a place saved on one page's load would be read
 * on the next page's load (a Game Master who opened the Players page, then
 * the Overview, was put back on Players and stuck there). Those entries are
 * told apart by their address.
 */
export function historyKey(locationKey: string, address: string): string {
  return locationKey === "default" ? `default:${address}` : locationKey;
}
