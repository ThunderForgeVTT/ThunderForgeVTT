import {
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import {
  setLoreEntryImagery,
  uploadLoreImage,
  type LoreEntryImageryInput,
} from "@/api/lore";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { Switch } from "@thunderforge/ui/switch.tsx";
import { focalPosition } from "@/pages/world/lore/LoreCover";
import { GenerateImageButton } from "@/components/images/GenerateImageButton";
import { ImageProvenanceMark } from "@/components/images/ImageProvenanceMark";
import { useImageProvenance } from "@/hooks/useImageProvenance";
import type { LoreEntryRecord } from "@/types/lore";

/** How far an arrow key moves the focal point. */
const FOCAL_STEP = 0.05;

/** The crops a cover is seen at, so the focal point can be checked in each. */
const CROPS: { label: string; aspect: string }[] = [
  { label: "Wide page", aspect: "aspect-[3/1]" },
  { label: "Phone", aspect: "aspect-[2/1]" },
  { label: "Thumbnail", aspect: "aspect-square" },
];

export interface LoreImageryEditorProps {
  entry: LoreEntryRecord;
  onEntryChanged: (entry: LoreEntryRecord) => void;
}

/**
 * Spec 108 (US1): the look of an entry, on its edit page. A cover with a
 * focal point checked in every crop it is shown at, a lead image with its
 * caption, and the drop cap. Each change saves at once; the text does not
 * have to be saved for the look to change.
 */
export function LoreImageryEditor({
  entry,
  onEntryChanged,
}: LoreImageryEditorProps) {
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [caption, setCaption] = useState(entry.lead?.caption ?? "");
  const coverInput = useRef<HTMLInputElement>(null);
  const leadInput = useRef<HTMLInputElement>(null);
  const captionId = useId();
  const cover = entry.cover ?? null;
  // Spec 112 US5: the generated mark on the cover and the lead.
  const { marks } = useImageProvenance(
    { kind: "lore", loreEntryId: entry.id },
    `${cover?.assetId}:${entry.lead?.assetId}`,
  );
  type Again = { prompt: string; negativePrompt: string } | null;
  const [coverAgain, setCoverAgain] = useState<Again>(null);
  const [leadAgain, setLeadAgain] = useState<Again>(null);

  const save = async (input: Omit<LoreEntryImageryInput, "loreEntryId">) => {
    setBusy(true);
    setStatus(null);
    try {
      onEntryChanged(
        await setLoreEntryImagery({ loreEntryId: entry.id, ...input }),
      );
    } catch (err) {
      setStatus(
        err instanceof Error
          ? err.message
          : "Could not change the entry's look.",
      );
    } finally {
      setBusy(false);
    }
  };

  const upload = async (file: File | undefined, which: "cover" | "lead") => {
    if (!file) return;
    setBusy(true);
    setStatus(null);
    try {
      const asset = await uploadLoreImage(entry.id, file);
      setBusy(false);
      await save(
        which === "cover"
          ? { coverAssetId: asset.id }
          : { leadAssetId: asset.id },
      );
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "The image could not be uploaded.",
      );
      setBusy(false);
    }
  };

  const setFocal = (x: number, y: number) =>
    void save({
      coverFocalX: Math.min(1, Math.max(0, x)),
      coverFocalY: Math.min(1, Math.max(0, y)),
    });

  const pickFocal = (event: MouseEvent<HTMLButtonElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    setFocal(
      (event.clientX - box.left) / box.width,
      (event.clientY - box.top) / box.height,
    );
  };

  const nudgeFocal = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (!cover) return;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-FOCAL_STEP, 0],
      ArrowRight: [FOCAL_STEP, 0],
      ArrowUp: [0, -FOCAL_STEP],
      ArrowDown: [0, FOCAL_STEP],
    };
    const move = moves[event.key];
    if (!move) return;
    event.preventDefault();
    setFocal(cover.focalX + move[0], cover.focalY + move[1]);
  };

  return (
    <Card className="grid gap-5 p-6" data-testid="lore-imagery-editor">
      <div>
        <h2 className="text-lg font-semibold">The look of this entry</h2>
        <p className="text-sm text-muted-foreground">
          Whoever may read the entry sees its pictures; hiding the entry hides
          them.
        </p>
      </div>

      <section className="grid gap-3" aria-labelledby={`${captionId}-cover`}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 id={`${captionId}-cover`} className="font-medium">
            Cover
          </h3>
          <div className="flex gap-2">
            <Button
              size="sm"
              variant="secondary"
              icon="map"
              disabled={busy}
              onClick={() => coverInput.current?.click()}
            >
              {cover ? "Replace cover" : "Upload a cover"}
            </Button>
            {cover ? (
              <Button
                size="sm"
                variant="ghost"
                icon="trash"
                disabled={busy}
                onClick={() => void save({ coverAssetId: null })}
              >
                Remove
              </Button>
            ) : null}
          </div>
          <GenerateImageButton
            worldId={entry.worldId}
            target={{ kind: "LORE_ENTRY", id: entry.id, role: "cover" }}
            slotLabel="cover"
            defaultShape="WIDE"
            // Accepting set the cover; saving it again returns the entry.
            onAccepted={(asset) => void save({ coverAssetId: asset.assetId })}
            again={coverAgain}
          />
          <ImageProvenanceMark
            mark={cover ? marks[cover.assetId] : undefined}
            onGenerateAgain={setCoverAgain}
            testId="lore-cover-generated"
          />
          <input
            ref={coverInput}
            type="file"
            accept="image/*"
            className="hidden"
            data-testid="lore-cover-upload"
            onChange={(e) => {
              void upload(e.target.files?.[0], "cover");
              e.target.value = "";
            }}
          />
        </div>
        {cover ? (
          <div className="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(0,14rem)]">
            <div className="grid gap-1.5">
              <button
                type="button"
                className="relative block cursor-crosshair overflow-hidden rounded-lg focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none"
                onClick={pickFocal}
                onKeyDown={nudgeFocal}
                aria-label="Focal point: click the part of the picture every crop must keep, or move it with the arrow keys"
                data-testid="lore-cover-focal"
              >
                <img src={cover.url} alt="" className="block w-full" />
                <span
                  aria-hidden
                  className="pointer-events-none absolute size-6 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow-[0_0_0_2px_rgb(0_0_0/0.5)]"
                  style={{
                    left: `${cover.focalX * 100}%`,
                    top: `${cover.focalY * 100}%`,
                  }}
                />
              </button>
              <p className="text-xs text-muted-foreground">
                Click what must stay in frame; every crop keeps it.
              </p>
            </div>
            <div
              className="grid content-start gap-2"
              aria-label="How the cover is cropped"
            >
              {CROPS.map((crop) => (
                <figure key={crop.label} className="grid gap-1">
                  <img
                    src={cover.url}
                    alt=""
                    className={`w-full rounded-md object-cover ${crop.aspect} ${crop.aspect === "aspect-square" ? "max-w-20" : ""}`}
                    style={{ objectPosition: focalPosition(cover) }}
                  />
                  <figcaption className="text-xs text-muted-foreground">
                    {crop.label}
                  </figcaption>
                </figure>
              ))}
            </div>
          </div>
        ) : null}
      </section>

      <section className="grid gap-3" aria-labelledby={`${captionId}-lead`}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 id={`${captionId}-lead`} className="font-medium">
            Lead image
          </h3>
          <div className="flex gap-2">
            <Button
              size="sm"
              variant="secondary"
              icon="map"
              disabled={busy}
              onClick={() => leadInput.current?.click()}
            >
              {entry.lead ? "Replace" : "Upload a lead image"}
            </Button>
            {entry.lead ? (
              <Button
                size="sm"
                variant="ghost"
                icon="trash"
                disabled={busy}
                onClick={() => void save({ leadAssetId: null })}
              >
                Remove
              </Button>
            ) : null}
          </div>
          <GenerateImageButton
            worldId={entry.worldId}
            target={{ kind: "LORE_ENTRY", id: entry.id, role: "lead" }}
            slotLabel="lead image"
            defaultShape="SQUARE"
            onAccepted={(asset) => void save({ leadAssetId: asset.assetId })}
            again={leadAgain}
          />
          <ImageProvenanceMark
            mark={entry.lead ? marks[entry.lead.assetId] : undefined}
            onGenerateAgain={setLeadAgain}
            testId="lore-lead-generated"
          />
          <input
            ref={leadInput}
            type="file"
            accept="image/*"
            className="hidden"
            data-testid="lore-lead-upload"
            onChange={(e) => {
              void upload(e.target.files?.[0], "lead");
              e.target.value = "";
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Sits beside the opening paragraph, which wraps around it like the
          first page of a book.
        </p>
        {entry.lead ? (
          <div className="flex flex-wrap items-end gap-3">
            <img
              src={entry.lead.thumbnailUrl}
              alt=""
              className="size-20 rounded-md object-cover"
            />
            <div className="min-w-0 flex-1">
              <Field label="Caption" htmlFor={captionId}>
                <Input
                  id={captionId}
                  value={caption}
                  maxLength={280}
                  placeholder="Mother Hesk, drawn by Pell"
                  onChange={(e) => setCaption(e.target.value)}
                  onBlur={() => {
                    if (caption !== (entry.lead?.caption ?? "")) {
                      void save({ leadCaption: caption });
                    }
                  }}
                  data-testid="lore-lead-caption"
                />
              </Field>
            </div>
          </div>
        ) : null}
      </section>

      <label className="flex items-start gap-3 text-sm">
        <Switch
          checked={entry.dropCap ?? false}
          disabled={busy}
          onCheckedChange={(checked) => void save({ dropCap: checked })}
          data-testid="lore-drop-cap"
        />
        <span>
          <span className="block font-medium">Drop cap</span>
          <span className="block text-muted-foreground">
            The opening paragraph's first letter, set large across several
            lines.
          </span>
        </span>
      </label>

      {status ? <StatusBadge variant="danger">{status}</StatusBadge> : null}
    </Card>
  );
}
