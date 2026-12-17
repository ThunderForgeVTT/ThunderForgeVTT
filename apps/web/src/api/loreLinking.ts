/**
 * Spec 113: lore that links itself. Linking as you write and its switch,
 * the whole world's link proposals, relationships between entries, the
 * world's relationship types, and the graph.
 */
import { postGraphQL } from "@/api/graphqlClient";

// ---------------------------------------------------------------------------
// US1: linking as you write.

export type LoreAutoLinkRecord = {
  target: { id: string; title: string };
  words: string;
  /** Made by the entry's current revision: the "Linked N names" count. */
  madeInCurrentRevision: boolean;
};

/** Whether the world links lore as it is written. */
export function getLoreAutoLink(worldId: string): Promise<boolean> {
  return postGraphQL<{ loreAutoLink: boolean }>(
    `
      query LoreAutoLink($worldId: UUID!) {
        loreAutoLink(worldId: $worldId)
      }
    `,
    { worldId },
  ).then((data) => data.loreAutoLink);
}

/** Turn linking as you write on or off. Whoever runs the world. */
export function setLoreAutoLink(
  worldId: string,
  on: boolean,
): Promise<boolean> {
  return postGraphQL<{ setLoreAutoLink: boolean }>(
    `
      mutation SetLoreAutoLink($worldId: UUID!, $on: Boolean!) {
        setLoreAutoLink(worldId: $worldId, on: $on)
      }
    `,
    { worldId, on },
  ).then((data) => data.setLoreAutoLink);
}

/** The links saves made in an entry's text; empty for non-editors. */
export function getLoreAutoLinks(
  loreEntryId: string,
): Promise<LoreAutoLinkRecord[]> {
  return postGraphQL<{ loreAutoLinks: LoreAutoLinkRecord[] }>(
    `
      query LoreAutoLinks($loreEntryId: UUID!) {
        loreAutoLinks(loreEntryId: $loreEntryId) {
          target { id title }
          words
          madeInCurrentRevision
        }
      }
    `,
    { loreEntryId },
  ).then((data) => data.loreAutoLinks);
}

/** Undo one automatic link: the words stay, and it is not made again. */
export function undoLoreAutoLink(input: {
  loreEntryId: string;
  targetEntryId: string;
  expectedCurrentRevisionId: string | null;
}): Promise<{ id: string; content: string; currentRevisionId: string | null }> {
  return postGraphQL<{
    undoLoreAutoLink: {
      id: string;
      content: string;
      currentRevisionId: string | null;
    };
  }>(
    `
      mutation UndoLoreAutoLink(
        $loreEntryId: UUID!
        $targetEntryId: UUID!
        $expectedCurrentRevisionId: UUID
      ) {
        undoLoreAutoLink(
          loreEntryId: $loreEntryId
          targetEntryId: $targetEntryId
          expectedCurrentRevisionId: $expectedCurrentRevisionId
        ) {
          id
          content
          currentRevisionId
        }
      }
    `,
    input,
  ).then((data) => data.undoLoreAutoLink);
}

// ---------------------------------------------------------------------------
// US2: link the whole world.

export type LoreLinkProposalRecord = {
  target: { id: string; title: string };
  words: string;
  sentence: string;
};

export type LoreLinkProposalGroupRecord = {
  sourceEntry: { id: string; title: string };
  expectedRevisionId: string | null;
  proposals: LoreLinkProposalRecord[];
};

export type LoreProposalDecision = {
  sourceEntryId: string;
  expectedRevisionId: string | null;
  acceptTargetIds: string[];
  rejectTargetIds: string[];
};

export type LoreProposalResultRecord = {
  sourceEntryId: string;
  outcome: "LINKED" | "CHANGED_SINCE" | "NOTHING_TO_DO";
  linked: number;
};

/** Every link the world's text would gain, grouped by entry. */
export function getLoreLinkProposals(
  worldId: string,
): Promise<LoreLinkProposalGroupRecord[]> {
  return postGraphQL<{ loreLinkProposals: LoreLinkProposalGroupRecord[] }>(
    `
      query LoreLinkProposals($worldId: UUID!) {
        loreLinkProposals(worldId: $worldId) {
          sourceEntry { id title }
          expectedRevisionId
          proposals {
            target { id title }
            words
            sentence
          }
        }
      }
    `,
    { worldId },
  ).then((data) => data.loreLinkProposals);
}

/** Accept or reject proposals; an entry saved since is left alone. */
export function applyLoreLinkProposals(
  worldId: string,
  decisions: LoreProposalDecision[],
): Promise<LoreProposalResultRecord[]> {
  return postGraphQL<{ applyLoreLinkProposals: LoreProposalResultRecord[] }>(
    `
      mutation ApplyLoreLinkProposals(
        $worldId: UUID!
        $decisions: [LoreProposalDecision!]!
      ) {
        applyLoreLinkProposals(worldId: $worldId, decisions: $decisions) {
          sourceEntryId
          outcome
          linked
        }
      }
    `,
    { worldId, decisions },
  ).then((data) => data.applyLoreLinkProposals);
}

// ---------------------------------------------------------------------------
// US3: relationships, the world's types, and the graph.

export type LoreRelationshipTypeRecord = {
  /** A built-in key (`member_of`) or one of the world's own types' ids. */
  key: string;
  forward: string;
  reverse: string | null;
  bothWays: boolean;
  builtIn: boolean;
  retired: boolean;
};

type EntryRef = { id: string; title: string; hidden?: boolean };

export type LoreRelationshipRecord = {
  id: string;
  source: EntryRef;
  target: EntryRef;
  type: LoreRelationshipTypeRecord;
  note: string | null;
  /** Present only for whoever runs the world. */
  gmOnly: boolean | null;
  aiAssisted: boolean;
};

export type LoreEntryRelationshipRecord = {
  relationship: LoreRelationshipRecord;
  wording: string;
  other: EntryRef;
};

export type LoreGraphRecord = {
  nodes: { entry: EntryRef & { slug: string }; kind: string | null }[];
  edges: LoreRelationshipRecord[];
  types: LoreRelationshipTypeRecord[];
};

const TYPE_FIELDS = "key forward reverse bothWays builtIn retired";
const RELATIONSHIP_FIELDS = `
  id
  source { id title }
  target { id title }
  type { ${TYPE_FIELDS} }
  note
  gmOnly
  aiAssisted
`;

export function getWorldLoreRelationshipTypes(
  worldId: string,
  includeRetired = false,
): Promise<LoreRelationshipTypeRecord[]> {
  return postGraphQL<{
    worldLoreRelationshipTypes: LoreRelationshipTypeRecord[];
  }>(
    `
      query WorldLoreRelationshipTypes($worldId: UUID!, $includeRetired: Boolean) {
        worldLoreRelationshipTypes(worldId: $worldId, includeRetired: $includeRetired) {
          ${TYPE_FIELDS}
        }
      }
    `,
    { worldId, includeRetired },
  ).then((data) => data.worldLoreRelationshipTypes);
}

export function getLoreEntryRelationships(
  loreEntryId: string,
): Promise<LoreEntryRelationshipRecord[]> {
  return postGraphQL<{
    loreEntryRelationships: LoreEntryRelationshipRecord[];
  }>(
    `
      query LoreEntryRelationships($loreEntryId: UUID!) {
        loreEntryRelationships(loreEntryId: $loreEntryId) {
          relationship { ${RELATIONSHIP_FIELDS} }
          wording
          other { id title }
        }
      }
    `,
    { loreEntryId },
  ).then((data) => data.loreEntryRelationships);
}

export function getWorldLoreGraph(worldId: string): Promise<LoreGraphRecord> {
  return postGraphQL<{ worldLoreGraph: LoreGraphRecord }>(
    `
      query WorldLoreGraph($worldId: UUID!) {
        worldLoreGraph(worldId: $worldId) {
          nodes { entry { id title slug } kind }
          edges { ${RELATIONSHIP_FIELDS} }
          types { ${TYPE_FIELDS} }
        }
      }
    `,
    { worldId },
  ).then((data) => data.worldLoreGraph);
}

export function addLoreRelationship(input: {
  sourceEntryId: string;
  targetEntryId: string;
  type: string;
  reversed?: boolean;
  note?: string | null;
  gmOnly?: boolean | null;
}): Promise<LoreRelationshipRecord> {
  return postGraphQL<{ addLoreRelationship: LoreRelationshipRecord }>(
    `
      mutation AddLoreRelationship($input: AddLoreRelationshipInput!) {
        addLoreRelationship(input: $input) { ${RELATIONSHIP_FIELDS} }
      }
    `,
    { input },
  ).then((data) => data.addLoreRelationship);
}

export function updateLoreRelationship(
  relationshipId: string,
  change: { note?: string | null; gmOnly?: boolean | null },
): Promise<LoreRelationshipRecord> {
  return postGraphQL<{ updateLoreRelationship: LoreRelationshipRecord }>(
    `
      mutation UpdateLoreRelationship(
        $relationshipId: UUID!
        $note: String
        $gmOnly: Boolean
      ) {
        updateLoreRelationship(
          relationshipId: $relationshipId
          note: $note
          gmOnly: $gmOnly
        ) { ${RELATIONSHIP_FIELDS} }
      }
    `,
    { relationshipId, ...change },
  ).then((data) => data.updateLoreRelationship);
}

export function removeLoreRelationship(
  relationshipId: string,
): Promise<boolean> {
  return postGraphQL<{ removeLoreRelationship: boolean }>(
    `
      mutation RemoveLoreRelationship($relationshipId: UUID!) {
        removeLoreRelationship(relationshipId: $relationshipId)
      }
    `,
    { relationshipId },
  ).then((data) => data.removeLoreRelationship);
}

export function createLoreRelationshipType(input: {
  worldId: string;
  forward: string;
  reverse: string | null;
  bothWays: boolean;
}): Promise<LoreRelationshipTypeRecord> {
  return postGraphQL<{
    createLoreRelationshipType: LoreRelationshipTypeRecord;
  }>(
    `
      mutation CreateLoreRelationshipType(
        $worldId: UUID!
        $forward: String!
        $reverse: String
        $bothWays: Boolean!
      ) {
        createLoreRelationshipType(
          worldId: $worldId
          forward: $forward
          reverse: $reverse
          bothWays: $bothWays
        ) { ${TYPE_FIELDS} }
      }
    `,
    input,
  ).then((data) => data.createLoreRelationshipType);
}

export function updateLoreRelationshipType(input: {
  typeId: string;
  forward?: string;
  reverse?: string | null;
  bothWays?: boolean;
}): Promise<LoreRelationshipTypeRecord> {
  return postGraphQL<{
    updateLoreRelationshipType: LoreRelationshipTypeRecord;
  }>(
    `
      mutation UpdateLoreRelationshipType(
        $typeId: UUID!
        $forward: String
        $reverse: String
        $bothWays: Boolean
      ) {
        updateLoreRelationshipType(
          typeId: $typeId
          forward: $forward
          reverse: $reverse
          bothWays: $bothWays
        ) { ${TYPE_FIELDS} }
      }
    `,
    input,
  ).then((data) => data.updateLoreRelationshipType);
}

export function retireLoreRelationshipType(
  typeId: string,
  retired: boolean,
): Promise<LoreRelationshipTypeRecord> {
  return postGraphQL<{
    retireLoreRelationshipType: LoreRelationshipTypeRecord;
  }>(
    `
      mutation RetireLoreRelationshipType($typeId: UUID!, $retired: Boolean!) {
        retireLoreRelationshipType(typeId: $typeId, retired: $retired) {
          ${TYPE_FIELDS}
        }
      }
    `,
    { typeId, retired },
  ).then((data) => data.retireLoreRelationshipType);
}

export function moveLoreRelationships(
  fromTypeId: string,
  toType: string,
): Promise<LoreRelationshipRecord[]> {
  return postGraphQL<{ moveLoreRelationships: LoreRelationshipRecord[] }>(
    `
      mutation MoveLoreRelationships($fromTypeId: UUID!, $toType: String!) {
        moveLoreRelationships(fromTypeId: $fromTypeId, toType: $toType) {
          ${RELATIONSHIP_FIELDS}
        }
      }
    `,
    { fromTypeId, toType },
  ).then((data) => data.moveLoreRelationships);
}

export function deleteLoreRelationshipType(typeId: string): Promise<boolean> {
  return postGraphQL<{ deleteLoreRelationshipType: boolean }>(
    `
      mutation DeleteLoreRelationshipType($typeId: UUID!) {
        deleteLoreRelationshipType(typeId: $typeId)
      }
    `,
    { typeId },
  ).then((data) => data.deleteLoreRelationshipType);
}
