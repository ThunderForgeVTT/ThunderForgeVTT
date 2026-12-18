import { useEffect, useSyncExternalStore } from "react";
import {
  fetchInstanceSettings,
  type ResolvedSetting,
} from "@/api/instanceSettings";
import { FEATURES_GROUP, refreshFeatureFlags } from "@/api/featureFlags";
import { refreshAdminFeatures } from "@/api/adminFeatures";

/**
 * Spec 115: one read of every setting, shared by every admin section.
 *
 * Fourteen sections each fetching the same list would be fourteen requests
 * for one answer, and a save in one section would leave the others stale.
 * One module-level copy, one request in flight, and every section told when
 * a save changes it.
 */

interface Snapshot {
  settings: ResolvedSetting[] | null;
  error: string | null;
}

let snapshot: Snapshot = { settings: null, error: null };
let inflight: Promise<void> | null = null;
const listeners = new Set<() => void>();

function publish(next: Snapshot) {
  snapshot = next;
  for (const listener of listeners) listener();
}

/** Read the settings again; every section sees the answer. */
export function reloadInstanceSettings(): Promise<void> {
  inflight ??= fetchInstanceSettings()
    .then((settings) => publish({ settings, error: null }))
    .catch((cause: unknown) =>
      publish({
        settings: snapshot.settings,
        error:
          cause instanceof Error
            ? cause.message
            : "The instance settings could not be read.",
      }),
    )
    .finally(() => {
      inflight = null;
    });
  return inflight;
}

/** A saved setting replaces its old copy everywhere at once. */
export function settingSaved(updated: ResolvedSetting) {
  publish({
    ...snapshot,
    settings:
      snapshot.settings?.map((setting) =>
        setting.key === updated.key ? updated : setting,
      ) ?? null,
  });
  // Spec 068 FR-013: the person who flipped a flag sees it take.
  if (updated.group === FEATURES_GROUP || updated.kind === "BOOL") {
    void refreshFeatureFlags();
    void refreshAdminFeatures();
  }
}

/** Several settings at once, as an Apply returns them. */
export function settingsApplied(updated: readonly ResolvedSetting[]) {
  const byKey = new Map(updated.map((setting) => [setting.key, setting]));
  publish({
    ...snapshot,
    settings:
      snapshot.settings?.map((setting) => byKey.get(setting.key) ?? setting) ??
      null,
  });
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

const read = () => snapshot;

export function useInstanceSettings(): Snapshot {
  const state = useSyncExternalStore(subscribe, read, read);
  useEffect(() => {
    if (!snapshot.settings && !inflight) void reloadInstanceSettings();
  }, []);
  return state;
}

/** Test seam. */
export function resetInstanceSettingsForTests() {
  snapshot = { settings: null, error: null };
  inflight = null;
  listeners.clear();
}
