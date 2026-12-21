/**
 * Spec 123 FR-035: the sections that left the world's system settings for
 * its Connections page, by the anchor that named them there.
 */
const MOVED_ANCHORS = new Set(["#lore-repository", "#authoring-tools"]);

/**
 * `/world/:id/settings/system#lore-repository` →
 * `/world/:id/settings/connections#lore-repository` (and `#authoring-tools`
 * likewise), else `null`. Only those two anchors: the rest of the settings
 * page stayed where it was.
 */
export function movedSettingsAnchor(
  pathname: string,
  hash: string,
): string | null {
  const match = /^(\/world\/[^/]+)\/settings\/system\/?$/.exec(pathname);
  return match && MOVED_ANCHORS.has(hash)
    ? `${match[1]}/settings/connections${hash}`
    : null;
}
