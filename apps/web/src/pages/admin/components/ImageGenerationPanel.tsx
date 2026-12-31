import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  closePictureReport,
  fetchImageGenerationsAdmin,
  openReportedRecord,
  type ImageGenerationCount,
  type ImageGenerationRecord,
  type LocalAiKey,
  type PictureReport,
} from "@/api/imageGeneration";
import { AdminTable } from "./AdminTable";

/**
 * Spec 112 US6, narrowed by spec 124 US5: how many pictures this instance's
 * people generated (counts by world, outcome and day, never who or what),
 * the suites connected, and the reports about generated pictures. A
 * picture's description opens only from its open report; opening it is
 * recorded and the person who asked is told.
 */
const COUNT_COLUMNS = ["Day", "World", "Outcome", "Pictures"] as const;
const COUNT_WIDTHS = ["20%", "40%", "25%", "15%"] as const;

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

type Load =
  | { state: "loading" }
  | { state: "failed"; message: string }
  | {
      state: "loaded";
      counts: ImageGenerationCount[];
      reports: PictureReport[];
      suites: LocalAiKey[];
    };

export function ImageGenerationPanel() {
  const [load, setLoad] = useState<Load>({ state: "loading" });

  const [version, setVersion] = useState(0);
  const refresh = useCallback(async () => {
    setVersion((v) => v + 1);
  }, []);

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
  }, [version]);

  return (
    <div className="grid gap-3" data-testid="admin-image-generation">
      <div className="grid gap-1">
        <h3 className="text-lg font-semibold">Image generation</h3>
        <p className="text-sm text-muted-foreground">
          How many pictures people made on their own local AI suites, the suites
          connected now, and pictures people reported. How a picture was asked
          for opens only from a report about it.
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
          <Reports reports={load.reports} onChanged={refresh} />
          {load.counts.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              Nothing generated in the last 30 days.
            </p>
          ) : (
            <AdminTable
              label="Pictures generated, last 30 days"
              columns={COUNT_COLUMNS}
              columnWidths={COUNT_WIDTHS}
              data-testid="admin-image-generation-table"
            >
              <tbody>
                {load.counts.map((c) => (
                  <tr
                    key={`${c.day}-${c.worldId}-${c.outcome}`}
                    className="border-b border-border align-top last:border-b-0"
                  >
                    <td className="px-3 py-2">{c.day}</td>
                    <th scope="row" className="px-3 py-2 text-left">
                      {c.worldName}
                    </th>
                    <td className="px-3 py-2">{c.outcome.toLowerCase()}</td>
                    <td className="px-3 py-2">{c.count}</td>
                  </tr>
                ))}
              </tbody>
            </AdminTable>
          )}
        </>
      )}
    </div>
  );
}

/** The open reports, oldest first, each with its own record and close. */
function Reports({
  reports,
  onChanged,
}: {
  reports: PictureReport[];
  onChanged: () => Promise<void>;
}) {
  if (reports.length === 0) {
    return (
      <p
        className="text-sm text-muted-foreground"
        data-testid="admin-picture-reports-none"
      >
        No open picture reports.
      </p>
    );
  }
  return (
    <section className="grid gap-2" data-testid="admin-picture-reports">
      <h4 className="font-medium">Reported pictures</h4>
      <ul className="grid gap-3">
        {reports.map((r) => (
          <ReportItem key={r.id} report={r} onChanged={onChanged} />
        ))}
      </ul>
    </section>
  );
}

function ReportItem({
  report,
  onChanged,
}: {
  report: PictureReport;
  onChanged: () => Promise<void>;
}) {
  const [confirming, setConfirming] = useState(false);
  const [record, setRecord] = useState<ImageGenerationRecord | null>(null);
  const [error, setError] = useState<string | null>(null);

  const open = async () => {
    setError(null);
    try {
      setRecord(await openReportedRecord(report.id));
      setConfirming(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const close = async () => {
    setError(null);
    try {
      await closePictureReport(report.id);
      await onChanged();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <li
      className="grid gap-2 rounded-md border border-border p-3 text-sm"
      data-testid="admin-picture-report"
    >
      <div className="flex flex-wrap items-start gap-3">
        {report.imageUrl ? (
          <img
            src={report.imageUrl}
            alt="The reported picture"
            className="h-24 w-24 rounded object-cover"
          />
        ) : null}
        <div className="grid gap-1">
          <p>
            {report.worldName ?? "A deleted world"}
            {report.targetKind ? `, ${report.targetKind.toLowerCase()}` : ""}
            {" · reported "}
            {dateTime.format(new Date(report.openedAt))}
          </p>
          <ul
            className="list-disc pl-5"
            data-testid="admin-picture-report-reasons"
          >
            {report.reasons.map((reason) => (
              <li key={reason.at}>{reason.reason}</li>
            ))}
          </ul>
          {report.promptViews > 0 ? (
            <p className="text-xs text-muted-foreground">
              Record opened {report.promptViews}{" "}
              {report.promptViews === 1 ? "time" : "times"}.
            </p>
          ) : null}
        </div>
      </div>
      {record ? (
        <dl
          className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1"
          data-testid="admin-image-generation-record"
        >
          <dt>Description</dt>
          <dd data-testid="admin-image-generation-record-prompt">
            {record.prompt || "—"}
          </dd>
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
      ) : confirming ? (
        <div className="grid gap-2" role="group" aria-label="Open the record">
          <p>
            The person who asked for this picture will be told that an
            administrator read its description while handling this report.
          </p>
          <div className="flex gap-2">
            <Button
              size="sm"
              onClick={() => void open()}
              data-testid="admin-picture-report-open-confirm"
            >
              Open and tell them
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => setConfirming(false)}
            >
              Cancel
            </Button>
          </div>
        </div>
      ) : null}
      {error ? (
        <p className="text-destructive" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex gap-2">
        {!record && !confirming ? (
          <Button
            size="sm"
            variant="secondary"
            onClick={() => setConfirming(true)}
            data-testid="admin-picture-report-open"
          >
            Open the record
          </Button>
        ) : null}
        <Button
          size="sm"
          variant="ghost"
          onClick={() => void close()}
          data-testid="admin-picture-report-close"
        >
          Close report
        </Button>
      </div>
    </li>
  );
}

export default ImageGenerationPanel;
