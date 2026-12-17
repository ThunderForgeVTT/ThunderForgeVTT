import { useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Switch } from "@thunderforge/ui/switch.tsx";
import {
  removeWorldImage,
  setWorldLinkPreviews,
  uploadWorldImage,
} from "@/api/worldImages";
import type { WorldImageRole, WorldImages } from "@/types/world";
import { GenerateImageButton } from "@/components/images/GenerateImageButton";
import { ImageProvenanceMark } from "@/components/images/ImageProvenanceMark";
import { useImageProvenance } from "@/hooks/useImageProvenance";

/**
 * Spec 105 US7 (FR-030, FR-033, FR-035): how a world looks, and whether a
 * shared link shows it.
 *
 * Four optional images, each uploaded, previewed and cleared on its own,
 * like an actor's portrait and token (`ActorImageryPanel`). Each preview is
 * shaped like the place its image is used, so what the Game Master sees
 * here is what the frame and the lore page show. Not optimistic: the server
 * transcodes and may refuse, and the refusal is the useful part.
 */
export interface WorldLookCardProps {
  worldId: string;
  images: WorldImages;
  linkPreviews: boolean;
  onImagesChange: (images: WorldImages) => void;
  onLinkPreviewsChange: (enabled: boolean) => void;
}

const EMPTY: WorldImages = {
  icon: null,
  header: null,
  background: null,
  map: null,
};

const SLOTS: readonly {
  role: WorldImageRole;
  key: keyof WorldImages;
  label: string;
  /** How the controls name it: "the world's {noun}". */
  noun: string;
  hint: string;
  previewClass: string;
}[] = [
  {
    role: "ICON",
    key: "icon",
    noun: "icon",
    label: "Icon",
    hint: "Beside the world's name, and on a shared link. Square works best.",
    previewClass: "size-16 rounded-lg",
  },
  {
    role: "HEADER",
    key: "header",
    noun: "header",
    label: "Header",
    hint: "A banner behind the world's name at the top of every page.",
    previewClass: "aspect-[4/1] w-full rounded-md",
  },
  {
    role: "BACKGROUND",
    key: "background",
    noun: "background",
    label: "Background",
    hint: "Behind the pages of the world, softened so text stays readable.",
    previewClass: "aspect-video w-full rounded-md",
  },
  {
    role: "MAP",
    key: "map",
    noun: "map",
    label: "World map",
    hint: "Leads the lore page, and opens full size to zoom and pan.",
    previewClass: "aspect-[3/2] w-full rounded-md",
  },
];

export function WorldLookCard({
  worldId,
  images,
  linkPreviews,
  onImagesChange,
  onLinkPreviewsChange,
}: WorldLookCardProps) {
  const [busy, setBusy] = useState<WorldImageRole | "previews" | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const current = images ?? EMPTY;
  // Spec 112 US5: the generated mark on each of the world's images.
  const { marks } = useImageProvenance(
    { kind: "world", worldId },
    SLOTS.map((slot) => current[slot.key]?.id ?? "").join(),
  );
  const [again, setAgain] = useState<
    Record<string, { prompt: string; negativePrompt: string } | null>
  >({});

  const upload = async (slot: (typeof SLOTS)[number], file: File) => {
    setBusy(slot.role);
    setStatus(null);
    try {
      const saved = await uploadWorldImage(worldId, slot.role, file);
      onImagesChange({ ...current, [slot.key]: saved });
      setStatus(`${slot.label} saved.`);
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Upload failed");
    } finally {
      setBusy(null);
    }
  };

  const remove = async (slot: (typeof SLOTS)[number]) => {
    setBusy(slot.role);
    setStatus(null);
    try {
      await removeWorldImage(worldId, slot.role);
      onImagesChange({ ...current, [slot.key]: null });
      setStatus(`${slot.label} removed.`);
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Removal failed");
    } finally {
      setBusy(null);
    }
  };

  const togglePreviews = async (enabled: boolean) => {
    setBusy("previews");
    setStatus(null);
    try {
      onLinkPreviewsChange(await setWorldLinkPreviews(worldId, enabled));
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Could not change that");
    } finally {
      setBusy(null);
    }
  };

  return (
    <Card className="@container grid gap-5 p-5" data-testid="world-look-card">
      <div className="grid gap-1">
        <h3 className="text-base font-semibold">The world's look</h3>
        <p className="text-sm text-muted-foreground">
          All optional. Each image is shown only to the world's members unless
          you share link previews below.
        </p>
      </div>

      <div className="grid grid-cols-[minmax(0,1fr)] gap-5 @md:grid-cols-[repeat(2,minmax(0,1fr))]">
        {SLOTS.map((slot) => {
          const image = current[slot.key];
          const isBusy = busy === slot.role;
          return (
            <div
              key={slot.role}
              className="grid min-w-0 content-start gap-2"
              data-testid={`world-look-slot-${slot.key}`}
            >
              <p className="text-xs font-semibold tracking-wider uppercase">
                {slot.label}
              </p>
              {image ? (
                <img
                  src={image.thumbUrl}
                  alt={`The world's ${slot.noun}`}
                  className={`border border-border bg-muted object-cover ${slot.previewClass}`}
                  data-testid={`world-look-preview-${slot.key}`}
                />
              ) : (
                <div
                  className={`grid place-items-center border border-dashed border-border text-xs text-muted-foreground ${slot.previewClass}`}
                  data-testid={`world-look-empty-${slot.key}`}
                >
                  None
                </div>
              )}
              <ImageProvenanceMark
                mark={image ? marks[slot.key] : undefined}
                onGenerateAgain={(from) =>
                  setAgain((a) => ({ ...a, [slot.key]: from }))
                }
                testId={`world-look-generated-${slot.key}`}
              />
              <p className="text-xs text-muted-foreground">{slot.hint}</p>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  type="file"
                  accept="image/png,image/jpeg,image/webp,image/gif"
                  disabled={isBusy}
                  className="w-full min-w-0 text-xs"
                  aria-label={`${image ? "Replace" : "Set"} the world's ${slot.noun}`}
                  data-testid={`world-look-input-${slot.key}`}
                  onChange={(event) => {
                    const file = event.target.files?.[0];
                    // Cleared, so the same file chosen again after a
                    // refusal still fires a change.
                    event.target.value = "";
                    if (file) void upload(slot, file);
                  }}
                />
                <GenerateImageButton
                  worldId={worldId}
                  target={{
                    kind: "WORLD",
                    id: worldId,
                    role: slot.role.toLowerCase(),
                  }}
                  slotLabel={slot.noun}
                  defaultShape={slot.role === "HEADER" ? "WIDE" : "SQUARE"}
                  onAccepted={(asset) => {
                    // Accepting ran the world's own upload for this role.
                    onImagesChange({
                      ...current,
                      [slot.key]: {
                        id: asset.assetId,
                        url: asset.url,
                        thumbUrl: asset.thumbnailUrl ?? asset.url,
                        width: asset.width,
                        height: asset.height,
                      },
                    });
                    setStatus(`${slot.label} saved.`);
                  }}
                  again={again[slot.key] ?? null}
                />
                {image ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={isBusy}
                    onClick={() => void remove(slot)}
                    aria-label={`Remove the world's ${slot.noun}`}
                    data-testid={`world-look-remove-${slot.key}`}
                  >
                    Remove
                  </Button>
                ) : null}
              </div>
            </div>
          );
        })}
      </div>

      <label className="flex items-start gap-3 rounded-lg border border-border p-4 text-sm">
        <Switch
          checked={linkPreviews}
          disabled={busy === "previews"}
          onCheckedChange={(checked) => void togglePreviews(checked)}
          data-testid="world-look-link-previews"
        />
        <span>
          <span className="block font-medium">Show link previews</span>
          <span className="block text-muted-foreground">
            {linkPreviews
              ? "On: a link to this world, pasted into a chat, shows its name, the start of its description, and its header or icon. Anyone with the link can see those. Nothing else is shared, and search engines are still told to stay away."
              : "Off: a link to this world shows only ThunderForge's own card, and says nothing about the world."}
          </span>
        </span>
      </label>

      {status ? (
        <p
          role="status"
          className="text-sm text-muted-foreground"
          data-testid="world-look-status"
        >
          {status}
        </p>
      ) : null}
    </Card>
  );
}
