/**
 * Spec 107 US3, moved for spec 114: the signed-in person's assistant
 * connections, with their recent calls, "more" and Disconnect.
 *
 * A hook so the Connections page's Assistants section never touches the
 * GraphQL client itself; `refetch` is its retry after a failed load.
 */

import { useCallback, useEffect, useState } from "react";
import {
  getMoreCalls,
  getMyAssistantConnections,
  revokeAssistantConnection,
} from "@/api/assistants";
import type { AssistantConnection } from "@/types/assistants";

export interface UseAssistantConnectionsResult {
  connections: AssistantConnection[] | null;
  error: string | null;
  refetch: () => Promise<void>;
  /** Loads the next page of a connection's recent calls. */
  more: (connection: AssistantConnection) => Promise<void>;
  revoke: (id: string) => Promise<void>;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function useAssistantConnections(): UseAssistantConnectionsResult {
  const [connections, setConnections] = useState<AssistantConnection[] | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setConnections(await getMyAssistantConnections());
      setError(null);
    } catch (e) {
      setError(message(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    getMyAssistantConnections()
      .then((c) => live && setConnections(c))
      .catch((e: unknown) => live && setError(message(e)));
    return () => {
      live = false;
    };
  }, []);

  const more = useCallback(async (connection: AssistantConnection) => {
    const cursor = connection.recentCalls.nextCursor;
    if (!cursor) return;
    try {
      const page = await getMoreCalls(connection.id, cursor);
      setConnections((current) =>
        (current ?? []).map((c) =>
          c.id === connection.id
            ? {
                ...c,
                recentCalls: {
                  calls: [...c.recentCalls.calls, ...page.calls],
                  nextCursor: page.nextCursor,
                },
              }
            : c,
        ),
      );
    } catch (e) {
      setError(message(e));
    }
  }, []);

  const revoke = useCallback(
    async (id: string) => {
      try {
        await revokeAssistantConnection(id);
      } catch (e) {
        setError(message(e));
        return;
      }
      await refetch();
    },
    [refetch],
  );

  return { connections, error, refetch, more, revoke };
}
