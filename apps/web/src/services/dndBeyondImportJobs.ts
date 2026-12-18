/**
 * Spec 118: one D&D Beyond import job, followed for the page.
 *
 * The server moves the job; this only listens. The subscription gives the
 * current state and every change. If it fails, the job is fetched every few
 * seconds instead until it ends (the fallback the spec allows). Nothing here
 * decides a state of its own.
 */

import {
  ENDED_STATES,
  fetchDndBeyondImportJob,
  type DndBeyondImportJob,
} from "@/api/dndBeyond";
import { subscribeToDndBeyondImportJob } from "@/engine/world/sync/subscriptionClient";

export const FALLBACK_POLL_MS = 3_000;

export interface JobFollowDeps {
  subscribe: typeof subscribeToDndBeyondImportJob;
  fetchJob: typeof fetchDndBeyondImportJob;
  setTimer: (fn: () => void, ms: number) => unknown;
  clearTimer: (handle: unknown) => void;
}

const defaultDeps: JobFollowDeps = {
  subscribe: subscribeToDndBeyondImportJob,
  fetchJob: fetchDndBeyondImportJob,
  setTimer: (fn, ms) => setTimeout(fn, ms),
  clearTimer: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

export function hasEnded(job: Pick<DndBeyondImportJob, "state">): boolean {
  return ENDED_STATES.includes(job.state);
}

/**
 * Follow a job until it ends or the returned function is called. `onJob`
 * receives each new state, never the same state twice in a row.
 */
export function followDndBeyondImportJob(
  jobId: string,
  onJob: (job: DndBeyondImportJob) => void,
  deps: JobFollowDeps = defaultDeps,
): () => void {
  let stopped = false;
  let last: string | null = null;
  let timer: unknown = null;
  let unsubscribe: (() => void) | null = null;

  const deliver = (job: DndBeyondImportJob): boolean => {
    const key = `${job.state}|${job.stateAt}`;
    if (key !== last) {
      last = key;
      onJob(job);
    }
    return hasEnded(job);
  };

  const poll = () => {
    if (stopped) return;
    deps
      .fetchJob(jobId)
      .then((job) => {
        if (stopped) return;
        if (!deliver(job)) timer = deps.setTimer(poll, FALLBACK_POLL_MS);
      })
      .catch(() => {
        if (!stopped) timer = deps.setTimer(poll, FALLBACK_POLL_MS);
      });
  };

  unsubscribe = deps.subscribe(jobId, {
    next: (job) => {
      if (!stopped) deliver(job);
    },
    error: () => {
      if (stopped) return;
      unsubscribe = null;
      poll();
    },
    complete: () => {
      unsubscribe = null;
    },
  });

  return () => {
    stopped = true;
    unsubscribe?.();
    if (timer !== null) deps.clearTimer(timer);
  };
}
