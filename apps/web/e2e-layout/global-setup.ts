import { rmSync } from "node:fs";
import { SCREENS_DIR } from "./record";

/** Spec 104: a run's screen records start empty, so staleness is this run's. */
export default function globalSetup(): void {
  if (process.env.LAYOUT_KEEP_SCREENS !== "1") {
    rmSync(SCREENS_DIR, { recursive: true, force: true });
  }
}
