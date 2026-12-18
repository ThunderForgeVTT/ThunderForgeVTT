import type { ImageGenerationStatus } from "@/api/imageGeneration";

/**
 * Spec 114 FR-018 (owner, 2026-12-17): what an image slot shows about
 * generating.
 *
 * - `button`: every prerequisite holds. Image generation is on, and one of
 *   the person's own local AI suites is connected (the server says
 *   generation is available). The caller already renders the slot's
 *   Generate only where the person may upload, as the server checks too.
 *   Otherwise no button at all, disabled or not, and no hint about
 *   connecting: the Connections page is where a person learns that.
 * - `dialog`: a Generate dialog is open. It stays, whatever the status now
 *   says, so a suite that drops mid-picture shows the picture's interrupted
 *   state instead of the dialog vanishing.
 */
export interface GenerateOffer {
  button: boolean;
  dialog: boolean;
}

export function generateOffer({
  flagOn,
  status,
  dialogOpen,
}: {
  flagOn: boolean;
  status: Pick<ImageGenerationStatus, "available"> | null;
  dialogOpen: boolean;
}): GenerateOffer {
  return {
    button: flagOn && status !== null && status.available,
    dialog: dialogOpen,
  };
}
