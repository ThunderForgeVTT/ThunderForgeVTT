import { useEffect, useSyncExternalStore } from "react";
import {
  getAdminSettingsData,
  recalculateDiskUsage,
  updateManifestKey,
  updateOAuthProvider,
  updateTwoFactorPolicy,
} from "@/api/admin";
import type {
  AdminSettingsData,
  AuthSecuritySettings,
  OAuthProviderConfig,
  SystemManifest,
  UpdateOAuthProviderInput,
} from "@/types/admin";

/**
 * Spec 115 T008: the page's one admin query, shared by the sections that
 * read it (overview usage, sign-in, storage, integrations).
 *
 * Each section is its own file and its own download, so the query cannot
 * live in the page and be handed down. One module copy, one request in
 * flight, and a write replaces its part everywhere at once.
 */

interface Snapshot {
  data: AdminSettingsData | null;
  error: string | null;
}

let snapshot: Snapshot = { data: null, error: null };
let inflight: Promise<void> | null = null;
const listeners = new Set<() => void>();

function publish(next: Snapshot) {
  snapshot = next;
  for (const listener of listeners) listener();
}

function patch(change: (data: AdminSettingsData) => AdminSettingsData) {
  if (snapshot.data) publish({ ...snapshot, data: change(snapshot.data) });
}

export function reloadAdminPageData(): Promise<void> {
  inflight ??= getAdminSettingsData()
    .then((data) => publish({ data, error: null }))
    .catch((cause: unknown) =>
      publish({
        data: snapshot.data,
        error:
          cause instanceof Error
            ? cause.message
            : "Failed to load admin settings.",
      }),
    )
    .finally(() => {
      inflight = null;
    });
  return inflight;
}

export async function saveOAuthProvider(
  providerId: string,
  config: UpdateOAuthProviderInput,
): Promise<OAuthProviderConfig> {
  const updated = await updateOAuthProvider(providerId, config);
  patch((data) => ({
    ...data,
    oauthProviders: data.oauthProviders.map((provider) =>
      provider.id === providerId ? updated : provider,
    ),
  }));
  return updated;
}

export async function saveManifestKey(
  key: string,
  value: string,
): Promise<SystemManifest> {
  const updated = await updateManifestKey(key, value);
  patch((data) => ({ ...data, systemManifest: updated }));
  return updated;
}

export async function refreshDiskUsage(): Promise<void> {
  const updated = await recalculateDiskUsage();
  patch((data) => ({ ...data, adminStats: updated }));
}

export async function saveTwoFactorPolicy(
  requiredForAllUsers: boolean,
): Promise<AuthSecuritySettings> {
  const updated = await updateTwoFactorPolicy(requiredForAllUsers);
  patch((data) => ({ ...data, authSecuritySettings: updated }));
  return updated;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

const read = () => snapshot;

export function useAdminPageData(): Snapshot {
  const state = useSyncExternalStore(subscribe, read, read);
  useEffect(() => {
    if (!snapshot.data && !inflight) void reloadAdminPageData();
  }, []);
  return state;
}

/** Test seam. */
export function resetAdminPageDataForTests() {
  snapshot = { data: null, error: null };
  inflight = null;
  listeners.clear();
}
