import { useEffect, useSyncExternalStore } from "react";
import {
  currentFeatureFlags,
  featureFlagsKnown,
  loadFeatureFlags,
  subscribeToFeatureFlags,
  type FeatureFlags,
} from "@/api/featureFlags";
import { useAuth } from "@/hooks/useAuth";

/**
 * Whether this instance has a feature switched on (spec 068 FR-013).
 *
 * The one way a component decides whether to show something a flag guards.
 * It reads as off until the server has answered, and for a flag this build
 * has never heard of.
 */
export function useFeatureFlag(key: string): boolean {
  return useFeatureFlags().flags[key] ?? false;
}

/**
 * Every flag at once, and whether the server has answered yet (spec 114):
 * for a page that decides from a list of flags which parts to show, and
 * must not call "switched off" what simply has not loaded.
 */
export function useFeatureFlags(): { flags: FeatureFlags; known: boolean } {
  const { user, isLoading } = useAuth();
  const who = user?.id ?? null;

  useEffect(() => {
    if (!isLoading) void loadFeatureFlags(who);
  }, [who, isLoading]);

  const flags = useSyncExternalStore(
    subscribeToFeatureFlags,
    currentFeatureFlags,
  );
  const known = useSyncExternalStore(
    subscribeToFeatureFlags,
    featureFlagsKnown,
  );
  return { flags, known };
}
