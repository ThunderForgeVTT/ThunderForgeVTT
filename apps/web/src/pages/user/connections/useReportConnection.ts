import { createContext, useContext, useEffect } from "react";

/** Spec 118 US9 (FR-134): a kind's state, in words as well as colour. */
export type ConnectionState = "connected" | "not_set" | "attention";

export interface ConnectionStatus {
  state: ConnectionState;
  /** One short line under the label ("Signed in as birdie"). */
  summary?: string;
  /**
   * The one primary action (FR-135). `target` is the id of the control
   * that does it; the card moves focus there. Where nothing on the page
   * does it, the target is the panel's instructions.
   */
  action: { label: string; target: string };
}

type Report = (status: ConnectionStatus | null) => void;

export const ConnectionReportContext = createContext<Report | null>(null);

/**
 * A panel tells its card where the connection stands, from data the panel
 * already loads: nothing is fetched twice, and a hidden kind loads nothing
 * (FR-133). Pass `null` while it is still loading. Outside a card it does
 * nothing, so a panel can be rendered on its own.
 */
export function useReportConnection(status: ConnectionStatus | null): void {
  const report = useContext(ConnectionReportContext);
  const key = status
    ? `${status.state}|${status.summary ?? ""}|${status.action.label}|${status.action.target}`
    : "";
  useEffect(() => {
    report?.(status);
    // The key stands for the status: a new object with the same contents
    // is not a change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [report, key]);
}
