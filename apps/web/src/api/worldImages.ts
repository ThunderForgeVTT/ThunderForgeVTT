import { postGraphQL, postGraphQLMultipart } from "@/api/graphqlClient";
import type { WorldImage, WorldImageRole } from "@/types/world";

/**
 * Spec 105 (FR-030, FR-035): a world's icon, header, background and map,
 * and whether a shared link shows its card. Each is the Game Master's; the
 * server refuses anyone else.
 */

const IMAGE_FIELDS = "id url thumbUrl width height";

export async function uploadWorldImage(
  worldId: string,
  role: WorldImageRole,
  file: Blob,
): Promise<WorldImage> {
  const data = await postGraphQLMultipart<{ uploadWorldImage: WorldImage }>(
    `
      mutation UploadWorldImage(
        $worldId: UUID!
        $role: WorldImageRole!
        $file: Upload!
      ) {
        uploadWorldImage(worldId: $worldId, role: $role, file: $file) {
          ${IMAGE_FIELDS}
        }
      }
    `,
    { worldId, role },
    file,
    "file",
  );
  return data.uploadWorldImage;
}

export async function removeWorldImage(
  worldId: string,
  role: WorldImageRole,
): Promise<boolean> {
  const data = await postGraphQL<{ removeWorldImage: boolean }>(
    `
      mutation RemoveWorldImage($worldId: UUID!, $role: WorldImageRole!) {
        removeWorldImage(worldId: $worldId, role: $role)
      }
    `,
    { worldId, role },
  );
  return data.removeWorldImage;
}

export async function setWorldLinkPreviews(
  worldId: string,
  enabled: boolean,
): Promise<boolean> {
  const data = await postGraphQL<{
    setWorldLinkPreviews: { linkPreviews: boolean };
  }>(
    `
      mutation SetWorldLinkPreviews($worldId: UUID!, $enabled: Boolean!) {
        setWorldLinkPreviews(worldId: $worldId, enabled: $enabled) {
          id
          linkPreviews
        }
      }
    `,
    { worldId, enabled },
  );
  return data.setWorldLinkPreviews.linkPreviews;
}
