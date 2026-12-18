import { lazy, Suspense, useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import type { AdminFeature } from "@/api/adminFeatures";
import { ADMIN_SECTIONS } from "../components/adminSections";
import { GuidedSetupLauncher } from "../guided/GuidedSetupLauncher";
import { FeatureSwitch } from "./FeatureSwitch";
import { useAdminFeatures } from "./useAdminFeatures";

/**
 * Spec 115 US2: one card per feature. A card says what the feature does,
 * whether it is on, what it needs, and which admin sections it brings with
 * it. `?off=<id>` is where a switched-off section's old address lands: the
 * card is scrolled to and says the feature is off.
 */

// Records a duty requires stay reachable while their feature is off (FR-016).
const RECORDS: Record<
  string,
  React.LazyExoticComponent<() => React.ReactNode>
> = {
  "image-generation": lazy(
    retryImport(() =>
      import("../components/ImageGenerationPanel").then((m) => ({
        default: m.ImageGenerationPanel,
      })),
    ),
  ),
};

function sectionLabel(id: string): string {
  return ADMIN_SECTIONS.find((s) => s.id === id)?.label ?? id;
}

function FeatureCard({
  feature,
  highlighted,
  guiding,
}: {
  feature: AdminFeature;
  highlighted: boolean;
  /** Its guided setup is open, from `?guided=`. */
  guiding: boolean;
}) {
  const [recordsOpen, setRecordsOpen] = useState(false);
  const Records = RECORDS[feature.id];
  // FR-018: a feature that is off, and so has no section to hold its guided
  // setup, offers it here; Apply turns it on with the rest. It stays while
  // open, so the summary is not taken away by the feature coming on.
  const offersSetup =
    Boolean(feature.guidedSetup) &&
    !feature.lockedOffBy &&
    feature.source !== "ENVIRONMENT" &&
    (!feature.on || guiding);
  return (
    <Card
      surface="parchment"
      id={`feature-${feature.id}`}
      className={`grid min-w-0 scroll-mt-32 grid-cols-[minmax(0,1fr)] gap-3 p-5 ${guiding ? "md:col-span-2" : ""}`}
      data-testid={`feature-card-${feature.id}`}
    >
      <div className="grid gap-1">
        <h3 className="text-lg font-semibold">{feature.name}</h3>
        <p className="text-muted-foreground">{feature.description}</p>
      </div>
      {highlighted && !feature.on ? (
        <StatusBadge variant="info" data-testid="feature-off-notice">
          This feature is off. Its settings and content are kept; turn it on to
          use them again.
        </StatusBadge>
      ) : null}
      <FeatureSwitch feature={feature} />
      {offersSetup && feature.guidedSetup ? (
        <GuidedSetupLauncher id={feature.guidedSetup} />
      ) : null}
      {feature.sections.length > 0 ? (
        <p className="text-sm text-muted-foreground">
          {feature.on ? "Set up in" : "Brings back"}:{" "}
          {feature.sections.map(sectionLabel).join(", ")}
        </p>
      ) : null}
      {Records ? (
        <div className="grid gap-2">
          <button
            type="button"
            className="w-fit text-sm underline"
            aria-expanded={recordsOpen}
            onClick={() => setRecordsOpen((open) => !open)}
            data-testid={`feature-records-${feature.id}`}
          >
            {recordsOpen ? "Hide records" : "Show records"}
          </button>
          {recordsOpen ? (
            <Suspense fallback={<Loader label="Loading records" />}>
              <Records />
            </Suspense>
          ) : null}
        </div>
      ) : null}
    </Card>
  );
}

export function FeaturesSection() {
  const { features, failed } = useAdminFeatures();
  const [params] = useSearchParams();
  const off = params.get("off");
  const guided = params.get("guided");

  useEffect(() => {
    if (!off || !features) return;
    document
      .getElementById(`feature-${off}`)
      ?.scrollIntoView({ block: "start" });
  }, [off, features]);

  if (failed && !features) {
    return <StatusBadge variant="danger">Features did not load.</StatusBadge>;
  }
  if (!features) return <Loader label="Loading features" />;
  return (
    <div className="grid gap-4 md:grid-cols-2" data-testid="features-section">
      {features.map((feature) => (
        <FeatureCard
          key={feature.id}
          feature={feature}
          highlighted={feature.id === off}
          guiding={guided !== null && feature.guidedSetup === guided}
        />
      ))}
    </div>
  );
}
