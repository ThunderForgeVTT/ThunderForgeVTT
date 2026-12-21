import { postGraphQL } from "@/api/graphqlClient";

/**
 * Spec 123 US8: what a registered world's Discord channel hears, as its Game
 * Master asks for it.
 */

/** Whether the world is registered in a Discord channel the app may post to. */
export function getWorldPostsToDiscord(worldId: string): Promise<boolean> {
  return postGraphQL<{ worldPostsToDiscord: boolean }>(
    `query WorldPostsToDiscord($worldId: UUID!) { worldPostsToDiscord(worldId: $worldId) }`,
    { worldId },
  ).then((data) => data.worldPostsToDiscord);
}

export interface RecapDiscordPost {
  recapId: string;
  /** `false` when the recap was already posted: it posts once. */
  queued: boolean;
}

export function postRecapToDiscord(recapId: string): Promise<RecapDiscordPost> {
  return postGraphQL<{ postRecapToDiscord: RecapDiscordPost }>(
    `mutation PostRecapToDiscord($recapId: UUID!) { postRecapToDiscord(recapId: $recapId) { recapId queued } }`,
    { recapId },
  ).then((data) => data.postRecapToDiscord);
}
