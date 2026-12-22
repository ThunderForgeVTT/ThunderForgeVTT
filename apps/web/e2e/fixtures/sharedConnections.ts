import type { ChildProcess } from "node:child_process";
import type { Browser, Page } from "@playwright/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./helpers";
import { createKey, startWorker } from "./localAi";

/**
 * Spec 125: the table the `shared-connections-*` specs play at. A (the
 * world's Game Master here, unless a spec makes another) pairs the debug
 * worker; B joins as a player and claims a character; nothing is shared
 * yet.
 */

type Answer<T> = { data?: T; errors?: { message: string }[] };

export async function gql<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown> = {},
): Promise<T> {
  const res = await graphql<Answer<T>>(page, query, variables);
  if (res.errors?.length || !res.data) {
    throw new Error(`GraphQL failed: ${JSON.stringify(res.errors ?? res)}`);
  }
  return res.data;
}

/** A GraphQL call that is expected to be refused: its first error. */
export async function refused(
  page: Page,
  query: string,
  variables: Record<string, unknown> = {},
): Promise<{ message: string; code: string | undefined }> {
  const res = await graphql<{
    errors?: { message: string; extensions?: { code?: string } }[];
  }>(page, query, variables);
  const first = res.errors?.[0];
  if (!first) throw new Error(`expected a refusal: ${JSON.stringify(res)}`);
  return { message: first.message, code: first.extensions?.code };
}

/** The name a person's requests are recorded under (their username here). */
export async function nameOf(page: Page): Promise<string> {
  const { me } = await gql<{ me: { username: string } }>(
    page,
    `query { me { username } }`,
  );
  return me.username;
}

export async function idOf(page: Page): Promise<string> {
  const { me } = await gql<{ me: { id: string } }>(page, `query { me { id } }`);
  return me.id;
}

export interface Table {
  worldId: string;
  worldName: string;
  actorId: string;
  keyId: string;
  worker: ChildProcess;
  player: Page;
  sharerName: string;
  askerName: string;
}

export async function setTable(
  page: Page,
  browser: Browser,
  baseURL: string,
  label: string,
): Promise<Table> {
  const worldName = `${label} ${Date.now().toString(36)}`;
  const worldId = await registerAndCreateWorld(page, worldName);
  const sharerName = await nameOf(page);
  const { createActor } = await gql<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label: "Bryn Hollow", isNpc: false } },
  );
  const actorId = createActor.id;
  await gql(
    page,
    `mutation ($actorId: UUID!) {
      setActorAvailability(actorId: $actorId, available: true) { id }
    }`,
    { actorId },
  );
  const keyName = `e2e ${label} desktop`;
  const secret = await createKey(page, keyName);
  const worker = startWorker(baseURL, secret);
  const { myLocalAiKeys } = await gql<{
    myLocalAiKeys: { id: string; name: string }[];
  }>(page, `query { myLocalAiKeys { id name } }`);
  const keyId = myLocalAiKeys.find((k) => k.name === keyName)!.id;
  const player = await inviteAndJoinAsPlayer(browser, page, worldId, "e2eshx");
  const askerName = await nameOf(player);
  await gql(
    player,
    `mutation ($worldId: UUID!, $actorId: UUID!) {
      claimActor(worldId: $worldId, actorId: $actorId) { actorId }
    }`,
    { worldId, actorId },
  );
  return {
    worldId,
    worldName,
    actorId,
    keyId,
    worker,
    player,
    sharerName,
    askerName,
  };
}

export interface Rules {
  runMode: "AT_ONCE" | "WAITS_FOR_APPROVAL";
  dailyCap: number | null;
  targets: "OWN_CHARACTERS" | "WHAT_THEY_MAY_CHANGE";
  sharerFirst: boolean;
}

export const AT_ONCE: Rules = {
  runMode: "AT_ONCE",
  dailyCap: null,
  targets: "OWN_CHARACTERS",
  sharerFirst: true,
};

/** Shares the key with the world through the API: the share's id. */
export async function share(
  page: Page,
  keyId: string,
  worldId: string,
  rules: Rules = AT_ONCE,
): Promise<string> {
  const { shareConnection } = await gql<{ shareConnection: { id: string } }>(
    page,
    `mutation ($input: ShareConnectionInput!) { shareConnection(input: $input) { id } }`,
    { input: { kind: "LOCAL_AI", connectionId: keyId, worldId, rules } },
  );
  return shareConnection.id;
}

/** Opens the Generate dialog on the character's portrait. */
export async function openPortraitGenerate(
  player: Page,
  worldId: string,
  actorId: string,
) {
  await player.goto(`/world/${worldId}/actor/${actorId}/edit`);
  const generate = player.getByTestId("generate-image-actor-portrait");
  await generate.waitFor({ state: "visible", timeout: 30_000 });
  await generate.click();
  const dialog = player.getByTestId("generate-image-dialog");
  await dialog.waitFor({ state: "visible" });
  return dialog;
}
