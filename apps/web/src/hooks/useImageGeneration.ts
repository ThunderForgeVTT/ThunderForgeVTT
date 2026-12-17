/**
 * Spec 112: one image slot's generation, from asking to using the picture.
 *
 * Status says whether Generate is offered. `start` asks the server; the
 * job is then followed with `imageGenerationJob(waitSeconds: 25)`, which
 * answers as soon as the job changes, until it reaches a state that waits
 * on the person (FINISHED) or ends. `accept` and `discard` act on the
 * candidate. Nothing on the target changes until `accept`.
 *
 * The status is a plain fetch with `refetch()`: there is no push for it.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { GraphQLRequestError } from "@/api/graphqlClient";
import {
  FINAL_STATES,
  acceptGeneratedImage,
  cancelImageGeneration,
  discardGeneratedImage,
  fetchImageGenerationJob,
  fetchImageGenerationStatus,
  generateImage,
  type GenerateImageInput,
  type GeneratedImageAsset,
  type ImageGenerationJob,
  type ImageGenerationStatus,
} from "@/api/imageGeneration";

export interface ImageGenerationRefusal {
  code: string | null;
  message: string;
  retryAfterSeconds: number | null;
}

export function refusalOf(error: unknown): ImageGenerationRefusal {
  if (error instanceof GraphQLRequestError) {
    const ext = error.extensions[0] ?? {};
    const retry = ext.retryAfterSeconds;
    return {
      code: error.codes[0] ?? null,
      message: error.errors[0] ?? error.message,
      retryAfterSeconds: typeof retry === "number" ? retry : null,
    };
  }
  return {
    code: null,
    message: error instanceof Error ? error.message : String(error),
    retryAfterSeconds: null,
  };
}

/** Whether the job is still in the making. */
export function inMaking(job: ImageGenerationJob | null): boolean {
  return job !== null && (job.state === "WAITING" || job.state === "RUNNING");
}

/** Whether the job has ended for good. */
export function isFinal(job: ImageGenerationJob | null): boolean {
  return job !== null && FINAL_STATES.includes(job.state);
}

export interface UseImageGenerationResult {
  status: ImageGenerationStatus | null;
  job: ImageGenerationJob | null;
  refusal: ImageGenerationRefusal | null;
  busy: boolean;
  refetch: () => Promise<void>;
  start: (input: GenerateImageInput) => Promise<void>;
  cancel: () => Promise<void>;
  accept: () => Promise<GeneratedImageAsset | null>;
  discard: () => Promise<void>;
  /** Forget the job (after Use this, or to try again). */
  reset: () => void;
}

export function useImageGeneration(
  worldId: string,
  enabled: boolean,
): UseImageGenerationResult {
  const [status, setStatus] = useState<ImageGenerationStatus | null>(null);
  const [job, setJob] = useState<ImageGenerationJob | null>(null);
  const [refusal, setRefusal] = useState<ImageGenerationRefusal | null>(null);
  const [busy, setBusy] = useState(false);
  const following = useRef<string | null>(null);

  const refetch = useCallback(async () => {
    if (!enabled) return;
    try {
      setStatus(await fetchImageGenerationStatus(worldId));
    } catch {
      setStatus(null);
    }
  }, [worldId, enabled]);

  useEffect(() => {
    if (!enabled) return;
    let live = true;
    fetchImageGenerationStatus(worldId)
      .then((s) => live && setStatus(s))
      .catch(() => live && setStatus(null));
    return () => {
      live = false;
    };
  }, [worldId, enabled]);

  // Stop following when the component goes away.
  useEffect(
    () => () => {
      following.current = null;
    },
    [],
  );

  const follow = useCallback(async (first: ImageGenerationJob) => {
    following.current = first.id;
    let current = first;
    while (following.current === first.id && inMaking(current)) {
      try {
        current = await fetchImageGenerationJob(first.id, 25);
      } catch {
        // A dropped request: look again in a moment.
        await new Promise((r) => setTimeout(r, 2000));
        continue;
      }
      if (following.current === first.id) setJob(current);
    }
  }, []);

  const start = useCallback(
    async (input: GenerateImageInput) => {
      setRefusal(null);
      setBusy(true);
      try {
        const created = await generateImage(input);
        setJob(created);
        void follow(created);
      } catch (error) {
        setRefusal(refusalOf(error));
      } finally {
        setBusy(false);
      }
    },
    [follow],
  );

  const cancel = useCallback(async () => {
    if (!job) return;
    try {
      setJob(await cancelImageGeneration(job.id));
    } catch (error) {
      setRefusal(refusalOf(error));
    }
  }, [job]);

  const accept = useCallback(async () => {
    if (!job) return null;
    setBusy(true);
    try {
      const asset = await acceptGeneratedImage(job.id);
      following.current = null;
      setJob({ ...job, state: "ACCEPTED", asset });
      return asset;
    } catch (error) {
      setRefusal(refusalOf(error));
      return null;
    } finally {
      setBusy(false);
    }
  }, [job]);

  const discard = useCallback(async () => {
    if (!job) return;
    try {
      setJob(await discardGeneratedImage(job.id));
    } catch (error) {
      setRefusal(refusalOf(error));
    }
  }, [job]);

  const reset = useCallback(() => {
    following.current = null;
    setJob(null);
    setRefusal(null);
  }, []);

  return {
    status,
    job,
    refusal,
    busy,
    refetch,
    start,
    cancel,
    accept,
    discard,
    reset,
  };
}
