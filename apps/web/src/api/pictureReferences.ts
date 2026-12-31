import { withCsrf } from "@/api/http";
import { postGraphQL } from "@/api/graphqlClient";
import type { ImageGenerationTarget } from "@/api/imageGeneration";

/**
 * Spec 129: a character's approved reference sheet, and what a picture is
 * painted from; and the approved views of a location. The only file of this feature that talks to GraphQL;
 * components use `usePictureReferences`.
 *
 * Only someone who may set the character's art is ever told any of this:
 * for everyone else each of these is refused, whatever the reason.
 */

/** One approved picture. */
export interface ReferencePicture {
  versionId: string;
  version: number;
  url: string;
  width: number;
  height: number;
}

/** Spec 131: what a character is, said in every picture of it. */
export type DepictedAs = "WOMAN" | "MAN" | "SOMETHING_ELSE";

/** What is saved with a sheet, or asked for with a new one. */
export interface SheetDescription {
  /** What the character is, in a few words. */
  subject: string;
  /** Left out, what is saved stays. */
  depictedAs?: DepictedAs;
  /** The person's own words, with SOMETHING_ELSE. */
  depictedWords?: string | null;
}

export interface ActorReferenceSheet {
  actorId: string;
  /** What the character is, in a few words; null before the first sheet. */
  subject: string | null;
  /** Spec 131: null until answered. */
  depictedAs: DepictedAs | null;
  depictedWords: string | null;
  /** Null until a sheet is approved or uploaded, and once removed. */
  picture: ReferencePicture | null;
  /** What Draw starts from: the last portrait's words, or the
   * character's description. Always the person's to change. */
  suggestedWords: string;
  /** Whether a sheet can be started from the current portrait. */
  hasPortrait: boolean;
}

export type PictureReferenceKind = "SHEET" | "VIEW";

/** What `generateImage` is given: an actor's id, or a view's. */
export interface PictureReferenceInput {
  kind: PictureReferenceKind;
  id: string;
}

export interface SuggestedReference extends PictureReferenceInput {
  name: string;
  picture: ReferencePicture;
}

/** One view of a location. */
export interface PlaceView {
  id: string;
  name: string;
  /** What it looks like: what Draw starts from. */
  words: string;
  /** Null until one is approved or uploaded. */
  picture: ReferencePicture | null;
}

/** The built-in kind of entry that has views. */
export const PLACE_KIND = "location";

/** The server's own limit; it refuses a 13th whatever is shown here. */
export const MAX_PLACE_VIEWS = 12;

const PICTURE = `versionId version url width height`;
const SHEET = `actorId subject depictedAs depictedWords suggestedWords hasPortrait picture { ${PICTURE} }`;
const VIEW = `id name words picture { ${PICTURE} }`;

export async function fetchActorReferenceSheet(
  actorId: string,
): Promise<ActorReferenceSheet> {
  const data = await postGraphQL<{ actorReferenceSheet: ActorReferenceSheet }>(
    `query ActorReferenceSheet($actorId: UUID!) {
      actorReferenceSheet(actorId: $actorId) { ${SHEET} }
    }`,
    { actorId },
  );
  return data.actorReferenceSheet;
}

export async function updateActorReferenceSheet(
  actorId: string,
  described: SheetDescription,
): Promise<ActorReferenceSheet> {
  const data = await postGraphQL<{
    updateActorReferenceSheet: ActorReferenceSheet;
  }>(
    `mutation UpdateActorReferenceSheet(
      $actorId: UUID!
      $subject: String!
      $depictedAs: DepictedAs
      $depictedWords: String
    ) {
      updateActorReferenceSheet(
        actorId: $actorId
        subject: $subject
        depictedAs: $depictedAs
        depictedWords: $depictedWords
      ) { ${SHEET} }
    }`,
    { actorId, ...described },
  );
  return data.updateActorReferenceSheet;
}

export async function removeActorReferenceSheet(
  actorId: string,
): Promise<boolean> {
  const data = await postGraphQL<{ removeActorReferenceSheet: boolean }>(
    `mutation RemoveActorReferenceSheet($actorId: UUID!) {
      removeActorReferenceSheet(actorId: $actorId)
    }`,
    { actorId },
  );
  return data.removeActorReferenceSheet;
}

/** Uploads a sheet: the same one-time ticket an assistant asks for, then
 * the file itself. */
export async function uploadActorReferenceSheet(
  actorId: string,
  described: SheetDescription,
  file: Blob,
): Promise<void> {
  const data = await postGraphQL<{
    requestActorSheetUpload: { url: string };
  }>(
    `mutation RequestActorSheetUpload(
      $actorId: UUID!
      $subject: String!
      $depictedAs: DepictedAs
      $depictedWords: String
    ) {
      requestActorSheetUpload(
        actorId: $actorId
        subject: $subject
        depictedAs: $depictedAs
        depictedWords: $depictedWords
      ) { url }
    }`,
    { actorId, ...described },
  );
  await putTicket(data.requestActorSheetUpload.url, file);
}

export async function fetchPlaceViews(entryId: string): Promise<PlaceView[]> {
  const data = await postGraphQL<{ placeViews: PlaceView[] }>(
    `query PlaceViews($entryId: UUID!) {
      placeViews(entryId: $entryId) { ${VIEW} }
    }`,
    { entryId },
  );
  return data.placeViews;
}

export async function addPlaceView(
  entryId: string,
  name: string,
  words: string,
): Promise<void> {
  await postGraphQL(
    `mutation AddPlaceView($entryId: UUID!, $name: String!, $words: String!) {
      addPlaceView(entryId: $entryId, name: $name, words: $words) { id }
    }`,
    { entryId, name, words },
  );
}

export async function updatePlaceView(
  id: string,
  name: string,
  words: string,
): Promise<void> {
  await postGraphQL(
    `mutation UpdatePlaceView($id: UUID!, $name: String!, $words: String!) {
      updatePlaceView(id: $id, name: $name, words: $words) { id }
    }`,
    { id, name, words },
  );
}

export async function reorderPlaceViews(
  entryId: string,
  ids: string[],
): Promise<void> {
  await postGraphQL(
    `mutation ReorderPlaceViews($entryId: UUID!, $ids: [UUID!]!) {
      reorderPlaceViews(entryId: $entryId, ids: $ids) { id }
    }`,
    { entryId, ids },
  );
}

export async function removePlaceView(id: string): Promise<void> {
  await postGraphQL(
    `mutation RemovePlaceView($id: UUID!) { removePlaceView(id: $id) }`,
    { id },
  );
}

export async function uploadPlaceView(
  viewId: string,
  file: Blob,
): Promise<void> {
  const data = await postGraphQL<{ requestPlaceViewUpload: { url: string } }>(
    `mutation RequestPlaceViewUpload($viewId: UUID!) {
      requestPlaceViewUpload(viewId: $viewId) { url }
    }`,
    { viewId },
  );
  await putTicket(data.requestPlaceViewUpload.url, file);
}

async function putTicket(ticketUrl: string, file: Blob): Promise<void> {
  // The ticket names the instance's public address; the app is already on
  // it, perhaps by another name (a LAN address), so only the path is used.
  const { pathname } = new URL(ticketUrl, window.location.origin);
  const response = await fetch(pathname, {
    method: "PUT",
    headers: withCsrf({
      "Content-Type": file.type || "application/octet-stream",
    }),
    body: file,
  });
  if (response.ok) return;
  const body = (await response.json().catch(() => null)) as {
    message?: string;
  } | null;
  throw new Error(body?.message ?? "The picture could not be uploaded.");
}

/** What a picture of `target` is best painted from, for the dialog to
 * preselect: a character's own sheet, or a location's first view. */
export async function fetchSuggestedReferences(
  worldId: string,
  target: ImageGenerationTarget,
): Promise<SuggestedReference[]> {
  const data = await postGraphQL<{
    imageGenerationStatus: { suggestedReferences: SuggestedReference[] };
  }>(
    `query SuggestedReferences(
      $worldId: UUID!
      $target: ImageGenerationTargetInput!
    ) {
      imageGenerationStatus(worldId: $worldId, target: $target) {
        suggestedReferences { kind id name picture { ${PICTURE} } }
      }
    }`,
    { worldId, target },
  );
  return data.imageGenerationStatus.suggestedReferences;
}

/** A location someone may want in a picture. */
export interface ReferencePlace {
  id: string;
  title: string;
}

/** The world's locations whose views the caller may use: the ones they may
 * edit. */
export async function fetchReferencePlaces(
  worldId: string,
): Promise<ReferencePlace[]> {
  const data = await postGraphQL<{
    worldLoreEntries: (ReferencePlace & {
      kind: string | null;
      myPermissionLevel: string;
    })[];
  }>(
    `query ReferencePlaces($worldId: UUID!) {
      worldLoreEntries(worldId: $worldId) { id title kind myPermissionLevel }
    }`,
    { worldId },
  );
  return data.worldLoreEntries
    .filter((e) => e.kind === PLACE_KIND && e.myPermissionLevel !== "VIEWER")
    .map(({ id, title }) => ({ id, title }));
}

/** The world's characters whose sheets the caller may use. */
export async function fetchReferenceCharacters(
  worldId: string,
): Promise<{ id: string; label: string }[]> {
  const data = await postGraphQL<{
    worldActors: { id: string; label: string; myMayChangeImagery: boolean }[];
  }>(
    `query ReferenceCharacters($worldId: UUID!) {
      worldActors(worldId: $worldId) { id label myMayChangeImagery }
    }`,
    { worldId },
  );
  return data.worldActors
    .filter((a) => a.myMayChangeImagery)
    .map(({ id, label }) => ({ id, label }));
}
