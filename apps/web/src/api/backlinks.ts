import { postGraphQL } from "@/api/graphqlClient";

/** Spec 105 US5 (FR-022): what links to a thing, in the reader's view. */
export type LinkKind =
  | "LORE_ENTRY"
  | "ACTOR"
  | "ITEM"
  | "ABILITY"
  | "SCENE"
  | "OBJECTIVE";

export interface Backlink {
  kind: LinkKind;
  id: string;
  title: string;
  /** In-app address of the source, by id. */
  href: string;
}

export async function getBacklinks(
  worldId: string,
  kind: LinkKind,
  id: string,
): Promise<Backlink[]> {
  const data = await postGraphQL<{ backlinks: Backlink[] }>(
    `
      query Backlinks($worldId: UUID!, $kind: LinkKind!, $id: UUID!) {
        backlinks(worldId: $worldId, kind: $kind, id: $id) {
          kind
          id
          title
          href
        }
      }
    `,
    { worldId, kind, id },
  );
  return data.backlinks;
}
