import { useEffect, useState } from "react";
import {
  getAssistantUsageByAccount,
  type AssistantAccountUsage,
} from "@/api/assistants";
import { bytes } from "@/pages/user/assistants/bytes";
import { AdminTable } from "./AdminTable";

/**
 * Spec 107 T083 (SC-010): what AI assistants wrote on this instance, per
 * account and month, over the last three months: content written through
 * assistants, and books brought in through their import links. It is what
 * the operator watches for storage, beside the disk usage.
 */
const COLUMNS = ["Account", "Month", "Writes", "Stored"] as const;
const WIDTHS = ["40%", "20%", "16%", "24%"] as const;

type Load =
  | { state: "loading" }
  | { state: "failed"; message: string }
  | { state: "loaded"; rows: AssistantAccountUsage[] };

export function AssistantsUsagePanel() {
  const [load, setLoad] = useState<Load>({ state: "loading" });

  useEffect(() => {
    let live = true;
    getAssistantUsageByAccount(3).then(
      (rows) => live && setLoad({ state: "loaded", rows }),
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
    <div className="grid gap-3" data-testid="admin-assistants-usage">
      <div className="grid gap-1">
        <h3 className="text-lg font-semibold">AI assistants</h3>
        <p className="text-sm text-muted-foreground">
          What assistants wrote for each account over the last three months,
          books imported through their links included.
        </p>
      </div>
      {load.state === "loading" ? (
        <p className="text-sm text-muted-foreground">Loading…</p>
      ) : load.state === "failed" ? (
        <p className="text-sm text-destructive" role="alert">
          {load.message}
        </p>
      ) : load.rows.length === 0 ? (
        <p
          className="text-sm text-muted-foreground"
          data-testid="admin-assistants-usage-empty"
        >
          No assistant has written anything in the last three months.
        </p>
      ) : (
        <AdminTable
          label="Assistant writing by account"
          columns={COLUMNS}
          columnWidths={WIDTHS}
          data-testid="admin-assistants-usage-table"
        >
          <tbody>
            {load.rows.map((row) => (
              <tr
                key={`${row.user.id}-${row.month}`}
                className="border-b border-border align-top last:border-b-0"
                data-testid="admin-assistants-usage-row"
              >
                <th scope="row" className="px-3 py-3 text-left break-words">
                  {row.user.displayName}
                  <span className="block text-xs text-muted-foreground break-all">
                    {row.user.username}
                  </span>
                </th>
                <td className="px-3 py-3">{row.month}</td>
                <td className="px-3 py-3">{row.contentWrites}</td>
                <td className="px-3 py-3">{bytes(row.bytesWritten)}</td>
              </tr>
            ))}
          </tbody>
        </AdminTable>
      )}
    </div>
  );
}

export default AssistantsUsagePanel;
