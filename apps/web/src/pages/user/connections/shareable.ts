import { createContext, useContext } from "react";
import type { ConnectionKind } from "./kinds";

/**
 * Spec 125 US6 (FR-040): a kind's share declaration, handed by its card to
 * its section while sharing is on. A section offers "Share with a world"
 * on each connection only when this is set, so a kind becomes shareable by
 * its declaration in `kinds.ts` alone.
 */
export const ShareableContext =
  createContext<ConnectionKind["shareable"]>(undefined);

/** The section's kind's share declaration, or undefined when not shared. */
export function useShareable(): ConnectionKind["shareable"] {
  return useContext(ShareableContext);
}
