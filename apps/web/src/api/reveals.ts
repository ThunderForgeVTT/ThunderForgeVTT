import { postGraphQL } from "@/api/graphqlClient";
import type {
  KnowledgeRecord,
  RevealRecord,
  RevealTarget,
} from "@/types/reveals";

const REVEAL_FIELDS = `
  id
  targetKind
  targetId
  toActorId
  toActorLabel
  createdAt
`;

/** The reveals of one NPC or entry; empty for anyone but the Game Master. */
export async function getShownTo(
  target: RevealTarget,
  worldId: string,
  targetId: string,
): Promise<RevealRecord[]> {
  if (target === "ACTOR") {
    const data = await postGraphQL<{
      worldActors: { id: string; shownTo: RevealRecord[] }[];
    }>(
      `
        query ActorShownTo($worldId: UUID!) {
          worldActors(worldId: $worldId) { id shownTo { ${REVEAL_FIELDS} } }
        }
      `,
      { worldId },
    );
    return data.worldActors.find((a) => a.id === targetId)?.shownTo ?? [];
  }
  if (target === "OBJECTIVE" || target === "OBJECTIVE_TASK") {
    const data = await postGraphQL<{
      worldObjectives: {
        id: string;
        shownTo: RevealRecord[];
        tasks: { id: string; shownTo: RevealRecord[] }[];
      }[];
    }>(
      `
        query ObjectiveShownTo($worldId: UUID!) {
          worldObjectives(worldId: $worldId) {
            id
            shownTo { ${REVEAL_FIELDS} }
            tasks { id shownTo { ${REVEAL_FIELDS} } }
          }
        }
      `,
      { worldId },
    );
    const rows =
      target === "OBJECTIVE"
        ? data.worldObjectives
        : data.worldObjectives.flatMap((o) => o.tasks);
    return rows.find((row) => row.id === targetId)?.shownTo ?? [];
  }
  const data = await postGraphQL<{
    loreEntry: { shownTo: RevealRecord[] } | null;
  }>(
    `
      query LoreShownTo($worldId: UUID!, $slug: String!) {
        loreEntry(worldId: $worldId, slug: $slug) { shownTo { ${REVEAL_FIELDS} } }
      }
    `,
    { worldId, slug: targetId },
  );
  return data.loreEntry?.shownTo ?? [];
}

/** Shows it to the party, or with `toActorIds` to those characters only. */
export async function reveal(
  worldId: string,
  target: RevealTarget,
  targetId: string,
  toActorIds?: string[],
): Promise<RevealRecord[]> {
  const data = await postGraphQL<{ reveal: RevealRecord[] }>(
    `
      mutation Reveal(
        $worldId: UUID!
        $target: RevealTarget!
        $targetId: UUID!
        $toActorIds: [UUID!]
      ) {
        reveal(
          worldId: $worldId
          target: $target
          targetId: $targetId
          toActorIds: $toActorIds
        ) { ${REVEAL_FIELDS} }
      }
    `,
    { worldId, target, targetId, toActorIds: toActorIds ?? null },
  );
  return data.reveal;
}

export async function withdrawReveal(revealId: string): Promise<boolean> {
  const data = await postGraphQL<{ withdrawReveal: boolean }>(
    `
      mutation WithdrawReveal($revealId: UUID!) {
        withdrawReveal(revealId: $revealId)
      }
    `,
    { revealId },
  );
  return data.withdrawReveal;
}

/** What one character has been shown. */
export async function getActorKnowledge(
  worldId: string,
  actorId: string,
): Promise<KnowledgeRecord> {
  const data = await postGraphQL<{ actorKnowledge: KnowledgeRecord }>(
    `
      query ActorKnowledge($worldId: UUID!, $actorId: UUID!) {
        actorKnowledge(worldId: $worldId, actorId: $actorId) {
          met { id label }
          knows { id title }
          secretIds
        }
      }
    `,
    { worldId, actorId },
  );
  return data.actorKnowledge;
}
