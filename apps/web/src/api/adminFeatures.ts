import { postGraphQL } from "@/api/graphqlClient";
import { refreshFeatureFlags } from "@/api/featureFlags";
import { SETTING_FIELDS, type ResolvedSetting } from "@/api/instanceSettings";

/**
 * Spec 115 US2: the Features section's cards, and the one write a guided
 * setup or a switch makes.
 *
 * The cards come from the server (`adminFeatures`), including which admin
 * sections each owns, so the web never keeps its own copy of that map
 * (FR-013). A small store holds the last answer so the nav, the stream and
 * every switch see a change at once.
 */

export type FeatureSource = "ENVIRONMENT" | "INSTANCE" | "DEFAULT";

export interface FeatureNeed {
  capability: string;
  sentence: string;
}

export interface AdminFeature {
  id: string;
  switchKey: string;
  name: string;
  description: string;
  on: boolean;
  source: FeatureSource;
  fixedBy: string | null;
  lockedOffBy: string | null;
  needs: string[];
  needsUnmet: FeatureNeed[];
  whenOn: string;
  whenOff: string;
  sections: string[];
  guidedSetup: string | null;
  setupCompleted: boolean;
}

export interface ApplyRefusal {
  key: string;
  reason: string;
}

export interface ApplyResult {
  applied: boolean;
  changeSetId: string | null;
  settings: ResolvedSetting[];
  alsoTurnedOn: string[];
  refusals: ApplyRefusal[];
}

const FEATURE_FIELDS = `
  id switchKey name description on source fixedBy lockedOffBy needs
  needsUnmet { capability sentence }
  whenOn whenOff sections guidedSetup setupCompleted
`;

export async function fetchAdminFeatures(): Promise<AdminFeature[]> {
  const data = await postGraphQL<{ adminFeatures: AdminFeature[] }>(
    `query AdminFeatures { adminFeatures { ${FEATURE_FIELDS} } }`,
  );
  return data.adminFeatures;
}

export interface SettingValue {
  key: string;
  /** Null clears the stored value. */
  value: string | null;
}

/** Every change, or none: `refusals` non-empty means nothing was written. */
export async function applyInstanceSettings(
  changes: SettingValue[],
): Promise<ApplyResult> {
  const data = await postGraphQL<{ applyInstanceSettings: ApplyResult }>(
    `mutation ApplyInstanceSettings($changes: [SettingValueInput!]!) {
      applyInstanceSettings(changes: $changes) {
        applied changeSetId alsoTurnedOn
        refusals { key reason }
        settings { ${SETTING_FIELDS} }
      }
    }`,
    { changes },
  );
  const result = data.applyInstanceSettings;
  if (result.applied) {
    await refreshAdminFeatures();
    void refreshFeatureFlags();
  }
  return result;
}

type Listener = (features: AdminFeature[] | null) => void;
let current: AdminFeature[] | null = null;
let inflight: Promise<void> | null = null;
const listeners = new Set<Listener>();

export function adminFeaturesSnapshot(): AdminFeature[] | null {
  return current;
}

export function subscribeAdminFeatures(listener: Listener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Read the cards again and tell every subscriber. */
export function refreshAdminFeatures(): Promise<void> {
  inflight ??= fetchAdminFeatures()
    .then((next) => {
      current = next;
      for (const listener of listeners) listener(next);
    })
    .finally(() => {
      inflight = null;
    });
  return inflight;
}

/** Test seam. */
export function resetAdminFeaturesForTests(
  value: AdminFeature[] | null = null,
) {
  current = value;
  inflight = null;
  listeners.clear();
}

/** The sections owned by a card that is off, each with that card's id. */
export function hiddenSections(
  features: readonly AdminFeature[] | null,
): Map<string, string> {
  const hidden = new Map<string, string>();
  for (const feature of features ?? []) {
    if (feature.on) continue;
    for (const section of feature.sections) hidden.set(section, feature.id);
  }
  return hidden;
}
