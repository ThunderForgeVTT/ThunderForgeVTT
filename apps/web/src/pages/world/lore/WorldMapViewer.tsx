import { useCallback, useRef, useState } from "react";
import type { KeyboardEvent, PointerEvent, WheelEvent } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import { Link } from "react-router-dom";
import type { LorePinRecord } from "@/types/lore";
import type { WorldImage } from "@/types/world";
import { MapMarker } from "./LoreTimeAndPlace";

/**
 * Spec 105 (FR-032): the world map leads the lore page, and opens full size
 * to zoom and pan.
 *
 * A CSS transform on one image, not a map engine: the map is a picture the
 * Game Master drew or found, and reading it needs a closer look, not
 * layers. The wheel and a pinch zoom about the pointer, a drag pans, and
 * the keyboard has `+`, `-` and `0` (back to the whole map) and the arrows.
 */
export const MIN_SCALE = 1;
export const MAX_SCALE = 8;
const KEY_STEP = 1.25;
const PAN_STEP = 60;

interface View {
  scale: number;
  x: number;
  y: number;
}

const WHOLE: View = { scale: 1, x: 0, y: 0 };

export function clampScale(scale: number): number {
  return Math.min(MAX_SCALE, Math.max(MIN_SCALE, scale));
}

/** `view` zoomed to `scale` about the point `(px, py)`, measured from the
 * viewport's centre, so the point under the pointer stays put. */
export function zoomAbout(
  view: View,
  scale: number,
  px: number,
  py: number,
): View {
  const next = clampScale(scale);
  if (next === MIN_SCALE) return WHOLE;
  const ratio = next / view.scale;
  return {
    scale: next,
    x: px - (px - view.x) * ratio,
    y: py - (py - view.y) * ratio,
  };
}

export function WorldMapViewer({
  map,
  worldName,
  worldId,
  pins = [],
}: {
  map: WorldImage;
  worldName: string;
  /** Spec 108 (FR-032): entries pinned to the map lead to their pages. */
  worldId?: string;
  pins?: LorePinRecord[];
}) {
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<View>(WHOLE);
  const viewport = useRef<HTMLDivElement | null>(null);
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<number | null>(null);

  const fromCentre = useCallback((clientX: number, clientY: number) => {
    const box = viewport.current?.getBoundingClientRect();
    if (!box) return { px: 0, py: 0 };
    return {
      px: clientX - (box.left + box.width / 2),
      py: clientY - (box.top + box.height / 2),
    };
  }, []);

  const onWheel = (event: WheelEvent<HTMLDivElement>) => {
    const { px, py } = fromCentre(event.clientX, event.clientY);
    const factor = Math.exp(-event.deltaY * 0.0015);
    setView((v) => zoomAbout(v, v.scale * factor, px, py));
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    pointers.current.set(event.pointerId, {
      x: event.clientX,
      y: event.clientY,
    });
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const last = pointers.current.get(event.pointerId);
    if (!last) return;
    const now = { x: event.clientX, y: event.clientY };
    pointers.current.set(event.pointerId, now);

    if (pointers.current.size >= 2) {
      const [a, b] = [...pointers.current.values()];
      const distance = Math.hypot(a.x - b.x, a.y - b.y);
      if (pinch.current) {
        const { px, py } = fromCentre((a.x + b.x) / 2, (a.y + b.y) / 2);
        const ratio = distance / pinch.current;
        setView((v) => zoomAbout(v, v.scale * ratio, px, py));
      }
      pinch.current = distance;
      return;
    }
    setView((v) =>
      v.scale === MIN_SCALE
        ? v
        : { ...v, x: v.x + now.x - last.x, y: v.y + now.y - last.y },
    );
  };

  const onPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    pointers.current.delete(event.pointerId);
    if (pointers.current.size < 2) pinch.current = null;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const pan = (dx: number, dy: number) =>
      setView((v) =>
        v.scale === MIN_SCALE ? v : { ...v, x: v.x + dx, y: v.y + dy },
      );
    switch (event.key) {
      case "+":
      case "=":
        setView((v) => zoomAbout(v, v.scale * KEY_STEP, 0, 0));
        break;
      case "-":
      case "_":
        setView((v) => zoomAbout(v, v.scale / KEY_STEP, 0, 0));
        break;
      case "0":
        setView(WHOLE);
        break;
      case "ArrowLeft":
        pan(PAN_STEP, 0);
        break;
      case "ArrowRight":
        pan(-PAN_STEP, 0);
        break;
      case "ArrowUp":
        pan(0, PAN_STEP);
        break;
      case "ArrowDown":
        pan(0, -PAN_STEP);
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  return (
    <section
      aria-label="World map"
      className="grid gap-2"
      data-testid="world-map"
    >
      <button
        type="button"
        onClick={() => {
          setView(WHOLE);
          setOpen(true);
        }}
        className="group relative block overflow-hidden rounded-xl border border-border bg-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
        aria-label={`Open the map of ${worldName}`}
        data-testid="world-map-open"
      >
        <img
          src={map.url}
          alt={`Map of ${worldName}`}
          width={map.width}
          height={map.height}
          className="max-h-[28rem] w-full object-cover transition-transform duration-300 group-hover:scale-[1.02]"
        />
        <span className="absolute right-3 bottom-3 rounded-md bg-black/65 px-2 py-1 text-xs text-white">
          Open to zoom
        </span>
      </button>
      {worldId && pins.length > 0 ? (
        <nav
          aria-label="Places on the map"
          className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm"
          data-testid="world-map-places"
        >
          <span className="text-muted-foreground">On the map:</span>
          {pins.map((pin) => (
            <Link
              key={pin.loreEntryId}
              to={`/world/${worldId}/lore/${pin.loreEntryId}/view`}
              className="text-primary hover:underline"
            >
              {pin.title}
            </Link>
          ))}
        </nav>
      ) : null}

      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent
          className="grid h-[calc(100dvh-2rem)] max-w-[calc(100vw-2rem)] grid-rows-[auto_minmax(0,1fr)] gap-3 p-3 sm:max-w-[calc(100vw-2rem)]"
          data-testid="world-map-dialog"
        >
          <div className="flex flex-wrap items-center gap-2 pr-10">
            <DialogTitle className="mr-auto">Map of {worldName}</DialogTitle>
            <DialogDescription className="sr-only">
              Scroll or pinch to zoom, drag to move. Keys: plus and minus to
              zoom, 0 for the whole map, arrows to move.
            </DialogDescription>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() =>
                setView((v) => zoomAbout(v, v.scale / KEY_STEP, 0, 0))
              }
              aria-label="Zoom out"
              data-testid="world-map-zoom-out"
            >
              −
            </Button>
            <span
              className="w-12 text-center text-xs tabular-nums"
              data-testid="world-map-scale"
            >
              {Math.round(view.scale * 100)}%
            </span>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() =>
                setView((v) => zoomAbout(v, v.scale * KEY_STEP, 0, 0))
              }
              aria-label="Zoom in"
              data-testid="world-map-zoom-in"
            >
              +
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setView(WHOLE)}
              data-testid="world-map-reset"
            >
              Whole map
            </Button>
          </div>
          <div
            ref={viewport}
            tabIndex={0}
            role="img"
            aria-label={`Map of ${worldName}, ${Math.round(view.scale * 100)} percent`}
            className={`relative grid touch-none place-items-center overflow-hidden rounded-lg bg-black/90 select-none [container-type:size] focus-visible:outline-2 focus-visible:outline-ring ${view.scale > 1 ? "cursor-grab active:cursor-grabbing" : ""}`}
            onWheel={onWheel}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerUp}
            onKeyDown={onKeyDown}
            data-testid="world-map-viewport"
          >
            {/* Sized to fit the viewport at the map's own shape, so a pin's
                place on the picture is a place on this box. */}
            <div
              className="relative will-change-transform"
              style={{
                aspectRatio: `${map.width} / ${map.height}`,
                width: `min(100cqw, 100cqh * ${map.width / map.height})`,
                transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})`,
              }}
            >
              <img
                src={map.url}
                alt=""
                draggable={false}
                className="absolute inset-0 size-full object-fill"
                data-testid="world-map-image"
              />
              {worldId
                ? pins.map((pin) => (
                    <Link
                      key={pin.loreEntryId}
                      to={`/world/${worldId}/lore/${pin.loreEntryId}/view`}
                      aria-label={pin.title}
                      title={pin.title}
                      className="absolute origin-bottom rounded-full focus-visible:outline-2 focus-visible:outline-ring"
                      style={{
                        left: `${pin.x * 100}%`,
                        top: `${pin.y * 100}%`,
                        // The marker keeps its size while the map zooms.
                        transform: `translate(-50%, -100%) scale(${1 / view.scale})`,
                      }}
                      onPointerDown={(event) => event.stopPropagation()}
                      data-testid="world-map-pin"
                    >
                      <MapMarker title={pin.title} />
                    </Link>
                  ))
                : null}
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </section>
  );
}
