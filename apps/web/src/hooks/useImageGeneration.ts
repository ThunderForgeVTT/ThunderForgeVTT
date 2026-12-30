/**
 * Spec 112: one image slot's generation, from asking to using the picture.
 *
 * Status says whether Generate is offered. `start` asks the server; the
 * job is then followed with `imageGenerationJob(waitSeconds: 25)`, which
 * answers as soon as the job changes, until it reaches a state that waits
 * on the person (FINISHED) or ends. `accept` and `discard` act on the
 * candidate. Nothing on the target changes until `accept`.
 *
 * The status is a plain fetch with `refetch()`, asked again every few
 * seconds: there is no push for it.
 *
 * Spec 125: the status lists the generators the person may choose (their
 * own and those shared with the world). The last choice is remembered per
 * world in `localStorage` (`tf.generator.<worldId>`), and the rules of the
 * shared ones are read once from `worldConnectionShares`.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { GraphQLRequestError } from "@/api/graphqlClient";
import {
  fetchWorldConnectionShares,
  type ConnectionShareRules,
} from "@/api/connectionSharing";
import {
  rememberGeneratorChoice,
  rememberedGeneratorChoice,
  type ChoiceStorage,
} from "@/components/images/generatorChoice";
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

/** How often a shown slot asks whether generation is available. */
export const IMAGE_GENERATION_STATUS_POLL_MS = 5_000;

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

/**
 * Follows a job until it leaves the making, or until `stillFollowing` says
 * the caller stopped watching it. Each answer goes to `onChange`. A failed
 * look is tried again after `retryMs`.
 */
export async function followJob(
  first: ImageGenerationJob,
  look: (id: string) => Promise<ImageGenerationJob>,
  stillFollowing: () => boolean,
  onChange: (job: ImageGenerationJob) => void,
  retryMs = 2000,
): Promise<ImageGenerationJob> {
  let current = first;
  while (stillFollowing() && inMaking(current)) {
    try {
      current = await look(first.id);
    } catch {
      // A dropped request: look again in a moment.
      await new Promise((r) => setTimeout(r, retryMs));
      continue;
    }
    if (stillFollowing()) onChange(current);
  }
  return current;
}

/** The browser's `localStorage`, or null where there is none. */
function choiceStorage(): ChoiceStorage | null {
  try {
    return typeof window !== "undefined" ? window.localStorage : null;
  } catch {
    return null;
  }
}

export interface UseImageGenerationResult {
  status: ImageGenerationStatus | null;
  /** Spec 125: the rules of each generator shared with the world, by
   * share id; empty until read. */
  shareRules: Record<string, ConnectionShareRules>;
  /** Spec 125: the last generator chosen in this world: a share id, null
   * for one's own, undefined when none is remembered. */
  rememberedChoice: string | null | undefined;
  /** Spec 125: remember a choice for this world. */
  rememberChoice: (shareId: string | null) => void;
  job: ImageGenerationJob | null;
  refusal: ImageGenerationRefusal | null;
  busy: boolean;
  refetch: () => Promise<void>;
  start: (input: GenerateImageInput) => Promise<void>;
  cancel: () => Promise<void>;
  /** `confirmHidden`: players may see someone hidden in it (spec 129). */
  accept: (confirmHidden?: boolean) => Promise<GeneratedImageAsset | null>;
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
  const [shareRules, setShareRules] = useState<
    Record<string, ConnectionShareRules>
  >({});
  const [rememberedChoice, setRememberedChoice] = useState<
    string | null | undefined
  >(() => {
    const storage = choiceStorage();
    return storage ? rememberedGeneratorChoice(storage, worldId) : undefined;
  });

  const rememberChoice = useCallback(
    (shareId: string | null) => {
      const storage = choiceStorage();
      if (storage) rememberGeneratorChoice(storage, worldId, shareId);
      setRememberedChoice(shareId);
    },
    [worldId],
  );

  // The shared generators' rules, read again only when the set of shares
  // changes: they say which pictures a share reaches.
  const shareIds = (status?.generators ?? [])
    .map((g) => g.shareId)
    .filter((id): id is string => id !== null)
    .sort()
    .join(",");
  useEffect(() => {
    if (!enabled || shareIds === "") return;
    let live = true;
    fetchWorldConnectionShares(worldId)
      .then((sharing) => {
        if (!live) return;
        const rules: Record<string, ConnectionShareRules> = {};
        for (const share of sharing.shares) rules[share.id] = share.rules;
        setShareRules(rules);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [worldId, enabled, shareIds]);

  const refetch = useCallback(async () => {
    if (!enabled) return;
    try {
      setStatus(await fetchImageGenerationStatus(worldId));
    } catch {
      setStatus(null);
    }
  }, [worldId, enabled]);

  // Spec 114 FR-018: Generate shows only while a suite is connected, so the
  // status is asked again every few seconds (while the tab is in view) for
  // the button to appear soon after a suite connects and go when it drops.
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    const load = () => {
      if (typeof document !== "undefined" && document.hidden) return;
      fetchImageGenerationStatus(worldId)
        .then((s) => live && setStatus(s))
        .catch(() => live && setStatus(null));
    };
    load();
    const timer = setInterval(load, IMAGE_GENERATION_STATUS_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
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
    await followJob(
      first,
      (id) => fetchImageGenerationJob(id, 25),
      () => following.current === first.id,
      setJob,
    );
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

  const accept = useCallback(
    async (confirmHidden = false) => {
      if (!job) return null;
      setBusy(true);
      try {
        const asset = await acceptGeneratedImage(job.id, confirmHidden);
        following.current = null;
        setJob({ ...job, state: "ACCEPTED", asset });
        return asset;
      } catch (error) {
        setRefusal(refusalOf(error));
        return null;
      } finally {
        setBusy(false);
      }
    },
    [job],
  );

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
    shareRules,
    rememberedChoice,
    rememberChoice,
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
