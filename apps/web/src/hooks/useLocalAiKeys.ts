/**
 * Spec 112 US4: the signed-in person's connected generators (worker keys).
 *
 * Polls `myLocalAiKeys` every 5 s while mounted, so a suite started in a
 * terminal shows as connected without a reload. A new key's secret is
 * returned by `create` once and never fetched again.
 */

import { useCallback, useEffect, useState } from "react";
import {
  createLocalAiKey,
  fetchMyLocalAiKeys,
  revokeLocalAiKey,
  type LocalAiKey,
} from "@/api/imageGeneration";

export const LOCAL_AI_POLL_MS = 5_000;

export interface UseLocalAiKeysResult {
  keys: LocalAiKey[] | null;
  error: string | null;
  refetch: () => Promise<void>;
  create: (name: string) => Promise<string>;
  revoke: (id: string) => Promise<void>;
}

export function useLocalAiKeys(): UseLocalAiKeysResult {
  const [keys, setKeys] = useState<LocalAiKey[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setKeys(await fetchMyLocalAiKeys());
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    const load = () =>
      fetchMyLocalAiKeys()
        .then((k) => live && setKeys(k))
        .catch(
          (e: unknown) =>
            live && setError(e instanceof Error ? e.message : String(e)),
        );
    void load();
    const timer = setInterval(() => void load(), LOCAL_AI_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);

  const create = useCallback(
    async (name: string) => {
      const made = await createLocalAiKey(name);
      await refetch();
      return made.secret;
    },
    [refetch],
  );

  const revoke = useCallback(
    async (id: string) => {
      await revokeLocalAiKey(id);
      await refetch();
    },
    [refetch],
  );

  return { keys, error, refetch, create, revoke };
}
