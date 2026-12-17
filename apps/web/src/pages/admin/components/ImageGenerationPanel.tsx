import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  fetchImageGenerationRecord,
  fetchImageGenerationsAdmin,
  type ImageGenerationRecord,
  type ImageGenerationSummary,
  type LocalAiKey,
} from "@/api/imageGeneration";
import { AdminTable } from "./AdminTable";

/**
 * Spec 112 US6: what this instance's people generated on their own local AI
 * suites, and which suites are connected. No prompt in the list; an
 * administrator opens one record to answer a notice about it.
 */
const COLUMNS = [
  "When",
  "Who",
  "World",
  "For",
  "State",
  "Generator",
  "",
] as const;
const WIDTHS = ["16%", "16%", "18%", "10%", "12%", "16%", "12%"] as const;

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

type Load =
  | { state: "loading" }
  | { state: "failed"; message: string }
  | {
      state: "loaded";
      generations: ImageGenerationSummary[];
      suites: LocalAiKey[];
    };

export function ImageGenerationPanel() {
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [record, setRecord] = useState<ImageGenerationRecord | null>(null);

  useEffect(() => {
    let live = true;
    fetchImageGenerationsAdmin().then(
      (d) => live && setLoad({ state: "loaded", ...d }),
      (e: unknown) =>
        live &&
        setLoad({
          state: "failed",
          message: e instanceof Error ? e.message : String(e),
        }),
    );
    return () => {
      live = false;
    };
  }, []);

  return (
    <div className="grid gap-3" data-testid="admin-image-generation">
      <div className="grid gap-1">
        <h3 className="text-lg font-semibold">Image generation</h3>
        <p className="text-sm text-muted-foreground">
          Pictures people made on their own local AI suites, and the suites
          connected now. Open one to see how it was made.
        </p>
      </div>
      {load.state === "loading" ? (
        <p className="text-sm text-muted-foreground">Loading…</p>
      ) : load.state === "failed" ? (
        <p className="text-sm text-destructive" role="alert">
          {load.message}
        </p>
      ) : (
        <>
          <p className="text-sm" data-testid="admin-image-generation-suites">
            {load.suites.filter((s) => s.connected).length} of{" "}
            {load.suites.length} local AI suites connected
            {load.suites.length > 0
              ? `: ${load.suites
                  .map((s) => `${s.name} (${s.ownerName ?? "?"})`)
                  .join(", ")}`
              : "."}
          </p>
          {load.generations.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              Nothing generated yet.
            </p>
          ) : (
            <AdminTable
              label="Recent generations"
              columns={COLUMNS}
              columnWidths={WIDTHS}
              data-testid="admin-image-generation-table"
            >
              <tbody>
                {load.generations.map((g) => (
                  <tr
                    key={g.id}
                    className="border-b border-border align-top last:border-b-0"
                  >
                    <td className="px-3 py-2">
                      {dateTime.format(new Date(g.createdAt))}
                    </td>
                    <th scope="row" className="px-3 py-2 text-left">
                      {g.requestedByName}
                      {g.assistantClient ? (
                        <span className="block text-xs text-muted-foreground">
                          via {g.assistantClient}
                        </span>
                      ) : null}
                    </th>
                    <td className="px-3 py-2">{g.worldName}</td>
                    <td className="px-3 py-2">{g.targetKind.toLowerCase()}</td>
                    <td className="px-3 py-2">{g.state.toLowerCase()}</td>
                    <td className="px-3 py-2">{g.workerName ?? "—"}</td>
                    <td className="px-3 py-2">
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() =>
                          void fetchImageGenerationRecord(g.id).then(setRecord)
                        }
                      >
                        Record
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </AdminTable>
          )}
          {record ? (
            <dl
              className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm"
              data-testid="admin-image-generation-record"
            >
              <dt>Description</dt>
              <dd>{record.prompt}</dd>
              <dt>Left out</dt>
              <dd>{record.negativePrompt || "—"}</dd>
              <dt>Model</dt>
              <dd>{record.modelLabel ?? "—"}</dd>
              <dt>Seed</dt>
              <dd>{record.seed ?? "—"}</dd>
              <dt>Size</dt>
              <dd>
                {record.width}×{record.height}
              </dd>
              <dt>Asked by</dt>
              <dd>{record.requestedByName}</dd>
            </dl>
          ) : null}
        </>
      )}
    </div>
  );
}

export default ImageGenerationPanel;
