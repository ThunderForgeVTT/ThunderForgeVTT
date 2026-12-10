import { useCallback, useRef, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Panel } from "@thunderforge/ui/panel/Panel.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { withCsrf } from "@/api/http";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import { recordMapImported } from "@/telemetry/firstSession";

export interface MapImportResult {
  wallsCreated: number;
  doorsCreated: number;
  lightsCreated: number;
  backgroundImageSet: boolean;
  skippedDegeneratePolygons: number;
  /** Of `wallsCreated`, the walls added at the map's edges (spec 088 FR-091). */
  perimeterWallsCreated?: number;
}

export interface MapImportToolProps {
  sceneId: string;
  onImportComplete?: (result: MapImportResult) => void;
  /**
   * Why this scene's grid and its background disagree, when they do.
   *
   * Server-computed and passed straight through — the rule lives in
   * `map_import::alignment` so there is one of it. Shown here because this is
   * the tool that fixes it: the only remedy is to import the file again.
   */
  gridMismatch?: string | null;
}

type ImportStatus = "idle" | "uploading" | "error";

interface ErrorPayload {
  error?: string;
}

/**
 * MapImportTool: canvas toolbar button that opens a file picker for a
 * Universal VTT (`.dd2vtt`) file and POSTs it to the REST map-import
 * endpoint, per specs/001-bevy-canvas-authoring T028.
 *
 * This is a plain `fetch` (not GraphQL) because the endpoint is a
 * `multipart/form-data` upload — see contracts/graphql.md's "Map Import
 * (REST, not GraphQL)" section. Auth/credentials mirror the GraphQL
 * client in `api/walls.ts`: same-origin cookies plus the CSRF header
 * helper (`withCsrf`) already used by every other mutating request in
 * this app (see `api/auth.ts`).
 *
 * GM-only: the caller (WorldPage) is responsible for only rendering this
 * component for the scene owner (FR-009), mirroring WallTool's gating.
 */
export function MapImportTool({
  sceneId,
  onImportComplete,
  gridMismatch,
}: MapImportToolProps) {
  const [status, setStatus] = useState<ImportStatus>("idle");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [lastResult, setLastResult] = useState<MapImportResult | null>(null);
  // Spec 088 FR-093: on by default, so a token cannot walk off the map.
  const [wallEdges, setWallEdges] = useState(true);
  const fileInputRef = useRef<HTMLInputElement>(null);

  const openFilePicker = useCallback(() => {
    fileInputRef.current?.click();
  }, []);

  const handleFileChange = useCallback(
    async (event: React.ChangeEvent<HTMLInputElement>) => {
      const file = event.target.files?.[0];
      // Reset the input so choosing the same file again re-triggers onChange.
      event.target.value = "";

      if (!file) {
        return;
      }

      setStatus("uploading");
      setErrorMessage(null);

      try {
        const formData = new FormData();
        formData.append("wallEdges", wallEdges ? "true" : "false");
        formData.append("file", file);

        const response = await fetch(`/api/scenes/${sceneId}/import/uvtt`, {
          method: "POST",
          credentials: "same-origin",
          headers: withCsrf(),
          body: formData,
        });

        if (!response.ok) {
          let message = `Import failed with status ${response.status}`;

          if (response.status === 403) {
            message =
              "You don't have permission to import a map into this scene.";
          } else if (response.status === 413) {
            message = "That file is too large to upload.";
          }

          try {
            const payload = (await response.json()) as ErrorPayload;
            if (payload?.error) {
              message = payload.error;
            }
          } catch {
            // Response body wasn't JSON; fall back to the status-based message.
          }

          setErrorMessage(message);
          setStatus("error");
          return;
        }

        const result = (await response.json()) as MapImportResult;
        recordMapImported("uvtt", wallEdges);
        setLastResult(result);
        setStatus("idle");
        onImportComplete?.(result);
      } catch {
        setErrorMessage(
          "Failed to upload the map file. Check your connection and try again.",
        );
        setStatus("error");
      }
    },
    [sceneId, onImportComplete, wallEdges],
  );

  return (
    <div className="grid gap-3" data-testid="map-import-tool">
      <input
        ref={fileInputRef}
        type="file"
        accept=".dd2vtt"
        className="hidden"
        onChange={(event) => void handleFileChange(event)}
      />

      <Button
        type="button"
        variant="secondary"
        icon="map"
        onClick={openFilePicker}
        disabled={status === "uploading"}
      >
        Import map
      </Button>

      <label className="flex items-center gap-2 text-sm text-muted-foreground">
        <Checkbox
          checked={wallEdges}
          data-testid="map-import-wall-edges"
          onCheckedChange={(checked) => setWallEdges(checked === true)}
        />
        Wall the map's edges
      </label>

      {status === "uploading" ? (
        <Panel variant="stone" className="grid gap-2">
          <Loader label="Uploading map..." />
        </Panel>
      ) : null}

      {status === "error" && errorMessage ? (
        <Panel variant="stone" className="grid gap-2" role="alert">
          <p className="text-xs font-semibold tracking-widest text-destructive uppercase">
            Import failed
          </p>
          <p className="text-sm text-destructive">{errorMessage}</p>
        </Panel>
      ) : null}

      {gridMismatch ? (
        // A warning, not an error, and it blocks nothing: the map is still
        // usable, its squares are just the wrong size. Shown whenever it is
        // true rather than once after an import, because the state it
        // describes is stored — it survives a reload, and so should the
        // notice, until someone re-imports.
        <Panel
          variant="stone"
          className="grid gap-1"
          role="status"
          data-testid="map-import-grid-mismatch"
        >
          <p className="text-xs font-semibold tracking-widest text-warning uppercase">
            Grid does not match the map
          </p>
          <p className="text-sm text-muted-foreground">{gridMismatch}</p>
        </Panel>
      ) : null}

      {status === "idle" && lastResult ? (
        <Panel
          variant="stone"
          className="grid gap-1"
          data-testid="map-import-success"
        >
          <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
            Map imported
          </p>
          <p className="text-sm text-muted-foreground">
            {lastResult.wallsCreated} walls, {lastResult.doorsCreated} doors,{" "}
            {lastResult.lightsCreated} lights
            {lastResult.perimeterWallsCreated
              ? ` (${lastResult.perimeterWallsCreated} of the walls at the map's edges)`
              : ""}
            {lastResult.skippedDegeneratePolygons > 0
              ? ` (${lastResult.skippedDegeneratePolygons} skipped)`
              : ""}
          </p>
        </Panel>
      ) : null}
    </div>
  );
}
