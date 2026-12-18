/**
 * Spec 118: the signed-in person's D&D Beyond connection. Every change
 * returns the connection as the server now holds it, so nothing is refetched
 * after a write.
 */

import { useCallback, useEffect, useState } from "react";
import {
  fetchDndBeyondConnection,
  removeDndBeyondConnection,
  removeDndBeyondSession,
  setDndBeyondSession,
  setDndBeyondUsername,
  type DndBeyondConnection,
} from "@/api/dndBeyond";

export interface UseDndBeyondConnectionResult {
  connection: DndBeyondConnection | null;
  error: string | null;
  refetch: () => Promise<void>;
  saveUsername: (username: string) => Promise<void>;
  remove: () => Promise<void>;
  saveSession: (value: string) => Promise<void>;
  removeSession: () => Promise<void>;
}

export function useDndBeyondConnection(): UseDndBeyondConnectionResult {
  const [connection, setConnection] = useState<DndBeyondConnection | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setConnection(await fetchDndBeyondConnection());
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    fetchDndBeyondConnection()
      .then((c) => live && setConnection(c))
      .catch(
        (e: unknown) =>
          live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, []);

  const saveUsername = useCallback(async (username: string) => {
    setConnection(await setDndBeyondUsername(username));
  }, []);
  const remove = useCallback(async () => {
    setConnection(await removeDndBeyondConnection());
  }, []);
  const saveSession = useCallback(async (value: string) => {
    setConnection(await setDndBeyondSession(value));
  }, []);
  const removeSession = useCallback(async () => {
    setConnection(await removeDndBeyondSession());
  }, []);

  return {
    connection,
    error,
    refetch,
    saveUsername,
    remove,
    saveSession,
    removeSession,
  };
}
