import { useEffect, useState } from "react";
import {
  adminFeaturesSnapshot,
  refreshAdminFeatures,
  subscribeAdminFeatures,
  type AdminFeature,
} from "@/api/adminFeatures";

/** The feature cards, kept current across every section that shows one. */
export function useAdminFeatures(): {
  features: AdminFeature[] | null;
  failed: boolean;
} {
  const [features, setFeatures] = useState(adminFeaturesSnapshot);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const unsubscribe = subscribeAdminFeatures(setFeatures);
    if (!adminFeaturesSnapshot()) {
      refreshAdminFeatures().catch(() => setFailed(true));
    }
    return unsubscribe;
  }, []);
  return { features, failed };
}
