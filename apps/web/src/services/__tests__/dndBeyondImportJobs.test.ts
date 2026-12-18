import { describe, expect, it, vi } from "vitest";
import type { DndBeyondImportJob, DndBeyondImportState } from "@/api/dndBeyond";
import {
  FALLBACK_POLL_MS,
  followDndBeyondImportJob,
  hasEnded,
  type JobFollowDeps,
} from "../dndBeyondImportJobs";

function job(state: DndBeyondImportState, at = state): DndBeyondImportJob {
  return {
    id: "j1",
    worldId: "w1",
    actorId: "a1",
    link: "https://www.dndbeyond.com/characters/1",
    state,
    reasonCode: null,
    reasonMessage: null,
    usedSession: false,
    importId: null,
    assistantClient: null,
    createdAt: "t0",
    stateAt: at,
    reviewExpiresAt: null,
  };
}

function harness() {
  let handlers: Parameters<JobFollowDeps["subscribe"]>[1] | null = null;
  const timers: Array<() => void> = [];
  const unsubscribe = vi.fn();
  const deps: JobFollowDeps = {
    subscribe: (_id, h) => {
      handlers = h;
      return unsubscribe;
    },
    fetchJob: vi.fn(),
    setTimer: (fn, ms) => {
      expect(ms).toBe(FALLBACK_POLL_MS);
      timers.push(fn);
      return timers.length;
    },
    clearTimer: vi.fn(),
  };
  return { deps, timers, unsubscribe, handlers: () => handlers! };
}

describe("followDndBeyondImportJob", () => {
  it("passes each new state once, from the subscription", () => {
    const h = harness();
    const seen: string[] = [];
    followDndBeyondImportJob("j1", (j) => seen.push(j.state), h.deps);
    h.handlers().next(job("QUEUED"));
    h.handlers().next(job("QUEUED"));
    h.handlers().next(job("DOWNLOADING"));
    h.handlers().next(job("READY_FOR_REVIEW"));
    expect(seen).toEqual(["QUEUED", "DOWNLOADING", "READY_FOR_REVIEW"]);
    expect(h.deps.fetchJob).not.toHaveBeenCalled();
  });

  it("falls back to fetching when the subscription fails, until the job ends", async () => {
    const h = harness();
    const fetchJob = h.deps.fetchJob as ReturnType<typeof vi.fn>;
    fetchJob
      .mockResolvedValueOnce(job("PARSING"))
      .mockResolvedValueOnce(job("DONE"));
    const seen: string[] = [];
    followDndBeyondImportJob("j1", (j) => seen.push(j.state), h.deps);
    h.handlers().error("socket closed");
    await vi.waitFor(() => expect(h.timers).toHaveLength(1));
    h.timers[0]!();
    await vi.waitFor(() => expect(seen).toEqual(["PARSING", "DONE"]));
    expect(h.timers).toHaveLength(1);
  });

  it("stops listening when disposed", () => {
    const h = harness();
    const onJob = vi.fn();
    const stop = followDndBeyondImportJob("j1", onJob, h.deps);
    stop();
    h.handlers().next(job("DONE"));
    expect(onJob).not.toHaveBeenCalled();
    expect(h.unsubscribe).toHaveBeenCalled();
  });

  it("knows the ended states", () => {
    for (const s of ["DONE", "FAILED", "CANCELLED", "EXPIRED"] as const) {
      expect(hasEnded(job(s))).toBe(true);
    }
    expect(hasEnded(job("IMPORTING"))).toBe(false);
  });
});
