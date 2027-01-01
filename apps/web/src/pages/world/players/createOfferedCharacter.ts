import { createActor, setActorAvailability } from "@/api/actors";
import type { WorldActorRecord } from "@/types/actor";

/**
 * Makes a player character and offers it at once, since that is what it is
 * made for. One that was made and could not be offered is still made:
 * `offerError` says so, and the offer can be finished later.
 */
export async function createOfferedCharacter(
  worldId: string,
  label: string,
): Promise<{ actor: WorldActorRecord; offerError: string | null }> {
  const actor = await createActor({ worldId, label, isNpc: false });
  try {
    return {
      actor: await setActorAvailability(actor.id, true),
      offerError: null,
    };
  } catch (err) {
    return {
      actor,
      offerError: `Made, but not yet offered: ${
        err instanceof Error ? err.message : "the offer was refused"
      }`,
    };
  }
}
