import type { ConnectionGroup, ConnectionKind } from "./kinds";

export interface ShownGroup {
  group: ConnectionGroup;
  kinds: readonly ConnectionKind[];
}

/**
 * Spec 118 US9 (FR-131, FR-133): what the Connections page draws. A kind is
 * shown only while its flag is on, under its group, in registry order; a
 * group is drawn only while it holds a shown kind, in the groups' order. An
 * unknown flag counts as off, so nothing shows before the flags are known.
 */
export function shownGroups(
  kinds: readonly ConnectionKind[],
  groups: readonly ConnectionGroup[],
  flags: Readonly<Record<string, boolean | undefined>>,
): ShownGroup[] {
  const on = kinds.filter((kind) => flags[kind.flag] === true);
  return groups.flatMap((group) => {
    const inGroup = on.filter((kind) => kind.group === group.id);
    return inGroup.length > 0 ? [{ group, kinds: inGroup }] : [];
  });
}
