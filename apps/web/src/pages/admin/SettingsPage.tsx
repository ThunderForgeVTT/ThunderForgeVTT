import {
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { Navigate, useLocation } from "react-router-dom";
import {
  getAdminSettingsData,
  recalculateDiskUsage,
  updateManifestKey,
  updateOAuthProvider,
  updateTwoFactorPolicy,
} from "@/api/admin";
import {
  getInstanceAccessSettings,
  type InstanceAccessSettings,
} from "@/api/instanceAccess";
import {
  SectionStream,
  type StreamSection,
} from "@thunderforge/ui/section-stream/SectionStream.tsx";
import { SEO } from "@/components/seo/SEO";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import { lazyNamed } from "@thunderforge/ui/section-stream/lazyNamed.ts";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import type {
  AdminBootstrapSettings,
  AdminSettingsData,
  AuthSecuritySettings,
  OAuthProviderConfig,
  SystemManifest,
  UpdateOAuthProviderInput,
} from "@/types/admin";
import type { SeoConfig } from "@/types/seo";
import { AfterSetupCard } from "./components/AfterSetupCard";
import { ADMIN_SECTIONS } from "./components/adminSections";
import { MetricsCard } from "./components/MetricsCard";
import { hiddenSections, type AdminFeature } from "@/api/adminFeatures";
import { FeatureSwitch } from "./features/FeatureSwitch";
import { useAdminFeatures } from "./features/useAdminFeatures";
import { useInstanceSettings } from "./useInstanceSettings";

// Every section that reads its own data is also its own download, fetched
// only when the stream comes near it. The four that share the page's one
// query (overview, configuration, storage, security) are light, and stay.
const OAuthProvidersTable = lazyNamed(
  () => import("./components/OAuthProvidersTable"),
  "OAuthProvidersTable",
);
const ManifestEditor = lazyNamed(
  () => import("./components/ManifestEditor"),
  "ManifestEditor",
);
const DiskUsageChart = lazyNamed(
  () => import("./components/DiskUsageChart"),
  "DiskUsageChart",
);
const SecurityPanel = lazyNamed(
  () => import("./components/SecurityPanel"),
  "SecurityPanel",
);
const AccessPanel = lazyNamed(
  () => import("./components/AccessPanel"),
  "AccessPanel",
);
const GitHubAppsPanel = lazyNamed(
  () => import("./components/GitHubAppsPanel"),
  "GitHubAppsPanel",
);
const InstanceSettingsPanel = lazyNamed(
  () => import("./components/InstanceSettingsPanel"),
  "InstanceSettingsPanel",
);
const ReadinessPanel = lazyNamed(
  () => import("./components/ReadinessPanel"),
  "ReadinessPanel",
);
const AssistantsUsagePanel = lazyNamed(
  () => import("./components/AssistantsUsagePanel"),
  "AssistantsUsagePanel",
);
// Spec 112: generations and connected local AI suites.
const ImageGenerationPanel = lazyNamed(
  () => import("./components/ImageGenerationPanel"),
  "ImageGenerationPanel",
);
const TelemetryPanel = lazyNamed(
  () => import("./TelemetryPanel"),
  "TelemetryPanel",
);
const MailPanel = lazyNamed(
  () => import("./components/MailPanel"),
  "MailPanel",
);
const LegalEnquiriesPanel = lazyNamed(
  () => import("./components/LegalEnquiriesPanel"),
  "LegalEnquiriesPanel",
);
const UndeliveredFeedbackPanel = lazyNamed(
  () => import("./components/UndeliveredFeedbackPanel"),
  "UndeliveredFeedbackPanel",
);
const ModerationReview = lazy(
  retryImport(() => import("./ModerationReviewPage")),
);
const PlayPauses = lazy(retryImport(() => import("./PlayPausesPage")));
// Spec 115: the new sections' own bodies.
const OverviewSection = lazyNamed(
  () => import("./overview/OverviewSection"),
  "OverviewSection",
);
const FeaturesSection = lazyNamed(
  () => import("./features/FeaturesSection"),
  "FeaturesSection",
);
const SectionSettings = lazyNamed(
  () => import("./sections/SectionSettings"),
  "SectionSettings",
);

export const settingsPageSeo: SeoConfig = {
  title: "Instance administration",
  description:
    "Run this ThunderForge instance: what needs attention, features, sign-in, mail, storage, legal duties and moderation.",
  canonicalPath: "/admin",
  noindex: true,
};

/** What each section says under its name. */
const DESCRIPTIONS: Record<string, string> = {
  overview:
    "What needs you first, then whether every part is working, then how much this instance holds.",
  features:
    "Each feature, on or off. Turning one off hides its sections and stops new use; its settings and content are kept.",
  identity:
    "Who runs this instance, what it is called, and how people reach you.",
  "sign-in":
    "Who may create an account, which providers people sign in with, and who has to prove who they are.",
  mail: "Set up mail, then prove it works.",
  storage: "Where files are kept, and how much disk this instance uses.",
  "image-generation": "Daily limits, providers, and the pictures people made.",
  assistants: "What AI assistants wrote, per account.",
  legal:
    "Who notices are served on, your policies, and everything a person outside this instance sent its operator.",
  moderation: "Takedown cases and repeat-infringer flags.",
  "play-pauses":
    "Pausing a world ends every live session in it at once, on every scene, and keeps it from being played until an operator lifts the pause. Nothing in the world is changed or removed.",
  integrations:
    "Which GitHub application each subsystem acts as, and the system manifest.",
  telemetry:
    "What this instance sends, where it goes, and the switch that stops it.",
  "all-settings":
    "Every setting, where its value came from, and who changed it. Filter it, or follow a setting to the section it lives in.",
  other: "Settings no section claims yet.",
};

/** The switch of the feature a section belongs to, drawn at its top. */
function switchFor(
  features: readonly AdminFeature[] | null,
  section: string,
): AdminFeature | undefined {
  return features?.find(
    (feature) => feature.sections.includes(section) || feature.id === section,
  );
}

/**
 * `/admin` and every `/admin/<section>`: the instance's administration, one
 * scrolling page whose sections keep their own addresses (`SectionStream`).
 */
export default function SettingsPage() {
  const [data, setData] = useState<AdminSettingsData | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [pageStatus, setPageStatus] = useState<string | null>(null);
  const [isRefreshingDisk, setIsRefreshingDisk] = useState(false);

  useEffect(() => {
    let active = true;
    void getAdminSettingsData()
      .then((response) => {
        if (active) setData(response);
      })
      .catch((error) => {
        if (active) {
          setLoadError(
            error instanceof Error
              ? error.message
              : "Failed to load admin settings.",
          );
        }
      });
    return () => {
      active = false;
    };
  }, []);

  const updateProvider = useCallback(
    async (
      providerId: string,
      config: UpdateOAuthProviderInput,
    ): Promise<OAuthProviderConfig> => {
      const updated = await updateOAuthProvider(providerId, config);
      setData((current) =>
        current
          ? {
              ...current,
              oauthProviders: current.oauthProviders.map((provider) =>
                provider.id === providerId ? updated : provider,
              ),
            }
          : current,
      );
      return updated;
    },
    [],
  );

  const updateManifest = useCallback(
    async (key: string, value: string): Promise<SystemManifest> => {
      const updated = await updateManifestKey(key, value);
      setData((current) =>
        current ? { ...current, systemManifest: updated } : current,
      );
      return updated;
    },
    [],
  );

  const refreshDiskUsage = useCallback(async () => {
    setIsRefreshingDisk(true);
    setPageStatus(null);
    try {
      const updated = await recalculateDiskUsage();
      setData((current) =>
        current ? { ...current, adminStats: updated } : current,
      );
      setPageStatus("Disk usage recalculated from the current data root.");
    } catch (error) {
      setPageStatus(
        error instanceof Error
          ? error.message
          : "Failed to recalculate disk usage.",
      );
    } finally {
      setIsRefreshingDisk(false);
    }
  }, []);

  const updateSecurity = useCallback(
    async (requiredForAllUsers: boolean): Promise<AuthSecuritySettings> => {
      const updated = await updateTwoFactorPolicy(requiredForAllUsers);
      setData((current) =>
        current ? { ...current, authSecuritySettings: updated } : current,
      );
      return updated;
    },
    [],
  );

  // The four sections that share the page's query wait for it here, inside
  // the section, so the rest of the page and its navigation never do.
  const withData = useCallback(
    (render: (loaded: AdminSettingsData) => ReactNode) =>
      data ? (
        render(data)
      ) : loadError ? (
        <StatusBadge variant="danger">{loadError}</StatusBadge>
      ) : (
        <Loader label="Loading admin settings" />
      ),
    [data, loadError],
  );

  const usage = useCallback(
    () =>
      withData((loaded) => (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-3">
          {metricItems(loaded).map((item) => (
            <MetricsCard key={item.title} {...item} />
          ))}
        </div>
      )),
    [withData],
  );

  const bodies = useMemo<Record<string, () => ReactNode>>(
    () => ({
      overview: () => (
        <OverviewSection
          before={<AfterSetupCard />}
          usage={usage()}
          readiness={<ReadinessPanel />}
        />
      ),
      features: () => <FeaturesSection />,
      identity: () => (
        <Card surface="parchment" className="grid gap-4 p-6">
          <SectionSettings section="identity" />
        </Card>
      ),
      "sign-in": () => (
        <div className="grid gap-4">
          <Card surface="parchment" className="grid gap-4 p-6">
            <h3 className="text-lg font-semibold">Who may create an account</h3>
            <AccessSection />
            <SectionSettings section="sign-in" />
          </Card>
          <Card surface="parchment" className="grid gap-4 p-6">
            <div className="grid gap-1">
              <h3 className="text-lg font-semibold">OAuth providers</h3>
              <p className="text-muted-foreground">
                Who people can sign in with, what each provider holds, and
                whether its button is on the sign-in page. Open a row to change
                one.
              </p>
            </div>
            {withData((loaded) => (
              <OAuthProvidersTable
                providers={loaded.oauthProviders}
                onSave={updateProvider}
              />
            ))}
          </Card>
          {withData((loaded) => (
            <Card surface="stone" className="grid gap-4 p-6">
              <SecurityPanel
                settings={loaded.authSecuritySettings}
                bootstrapSettings={
                  loaded.adminBootstrapSettings as AdminBootstrapSettings | null
                }
                coverage={loaded.twoFactorCoverage}
                onUpdate={updateSecurity}
              />
            </Card>
          ))}
        </div>
      ),
      mail: () => (
        <Card surface="stone" className="grid gap-4 p-6">
          <MailPanel />
        </Card>
      ),
      storage: () => (
        <div className="grid gap-4">
          <Card surface="parchment" className="grid gap-4 p-6">
            <SectionSettings section="storage" />
          </Card>
          {withData((loaded) => (
            <Card surface="stone" className="grid gap-4 p-6">
              <DiskUsageChart
                usage={loaded.adminStats.diskUsage}
                onRefresh={refreshDiskUsage}
                isRefreshing={isRefreshingDisk}
              />
            </Card>
          ))}
        </div>
      ),
      "image-generation": () => (
        <div className="grid gap-4">
          <Card surface="parchment" className="grid gap-4 p-6">
            <SectionSettings
              section="image-generation"
              except={["feature.image_generation"]}
            />
          </Card>
          {/* Spec 112: what people generated. */}
          <Card surface="stone" className="grid gap-4 p-6">
            <ImageGenerationPanel />
          </Card>
        </div>
      ),
      assistants: () => (
        <Card surface="stone" className="grid gap-4 p-6">
          {/* Spec 107 T083 (SC-010): assistants' writing, per account. */}
          <AssistantsUsagePanel />
        </Card>
      ),
      legal: () => (
        <div className="grid gap-4">
          <Card surface="parchment" className="grid gap-4 p-6">
            <SectionSettings section="legal" />
          </Card>
          <Card
            id="enquiries"
            surface="parchment"
            className="grid scroll-mt-32 gap-4 p-6"
          >
            <p className="max-w-[70ch] text-muted-foreground">
              Terms disputes come from the terms of service page and privacy
              requests from the privacy policy page; both reach this screen
              without the sender needing an account. Work each one down and mark
              it closed.
            </p>
            <LegalEnquiriesPanel />
          </Card>
          {/* Spec 037 FR-021: the same job, things people sent this instance
              that an operator has to act on. */}
          <Card
            id="feedback"
            surface="stone"
            className="grid scroll-mt-32 gap-4 p-6"
          >
            <div className="grid gap-1">
              <h3 className="text-lg font-semibold">
                Feedback waiting to be sent on
              </h3>
              <p className="text-muted-foreground">
                Received and kept. Sending it on is separate and can fail.
              </p>
            </div>
            <UndeliveredFeedbackPanel />
          </Card>
        </div>
      ),
      moderation: () => <ModerationReview />,
      "play-pauses": () => <PlayPauses />,
      integrations: () => (
        <div className="grid gap-4">
          {/* Spec 040 US5 / ADR-090: reads its own data. */}
          <Card
            id="github-applications"
            surface="parchment"
            className="grid scroll-mt-32 gap-4 p-6"
          >
            <div className="grid gap-1">
              <h3 className="text-lg font-semibold">GitHub applications</h3>
              <p className="text-muted-foreground">
                Which application each subsystem acts as, and where each value
                came from.
              </p>
            </div>
            <GitHubAppsPanel />
          </Card>
          <Card surface="parchment" className="grid gap-4 p-6">
            <div className="grid gap-1">
              <h3 className="text-lg font-semibold">System manifest</h3>
              <p className="text-muted-foreground">
                Every key in the manifest file, and which of them this screen
                may change.
              </p>
            </div>
            {withData((loaded) => (
              <ManifestEditor
                manifest={loaded.systemManifest}
                onSaveKey={updateManifest}
              />
            ))}
          </Card>
        </div>
      ),
      // Spec 086 FR-035.4 and Constitution VII: the disclosure is here
      // whether telemetry is on or off, so this section is never hidden.
      telemetry: () => (
        <Card
          id="telemetry-disclosure"
          surface="parchment"
          className="grid grid-cols-[minmax(0,1fr)] gap-4 p-6"
        >
          <TelemetryPanel />
          <SectionSettings section="telemetry" except={["telemetry.enabled"]} />
        </Card>
      ),
      "all-settings": () => (
        <Card surface="parchment" className="grid gap-4 p-6">
          <InstanceSettingsPanel />
        </Card>
      ),
      other: () => (
        <Card surface="parchment" className="grid gap-4 p-6">
          <SectionSettings section="other" />
        </Card>
      ),
    }),
    [
      withData,
      usage,
      updateProvider,
      updateManifest,
      refreshDiskUsage,
      isRefreshingDisk,
      updateSecurity,
    ],
  );

  const { features } = useAdminFeatures();
  const { settings } = useInstanceSettings();
  const hidden = useMemo(() => hiddenSections(features), [features]);
  const hasOther = Boolean(settings?.some((s) => s.section === "other"));

  const sections = useMemo<StreamSection[]>(
    () =>
      ADMIN_SECTIONS.filter(
        (section) =>
          !hidden.has(section.id) && (!section.conditional || hasOther),
      ).map((section) => {
        const body = bodies[section.id] ?? (() => null);
        const feature = switchFor(features, section.id);
        return {
          id: section.id,
          href: section.to,
          label: section.label,
          icon: section.icon,
          navTestId: section.testId,
          description: DESCRIPTIONS[section.id],
          // FR-017a: a feature's switch is also where its settings are.
          render: feature
            ? () => (
                <div className="grid gap-4">
                  <FeatureSwitch feature={feature} />
                  {body()}
                </div>
              )
            : body,
        };
      }),
    [bodies, features, hidden, hasOther],
  );

  // A section whose feature is off has no address of its own: it lands on
  // the feature's card, which says so (contracts/admin-routes.md).
  const location = useLocation();
  const here = location.pathname.replace(/^\/admin\/?/, "");
  const hiddenBy = here ? hidden.get(here) : undefined;
  if (hiddenBy) {
    return <Navigate to={`/admin/features?off=${hiddenBy}`} replace />;
  }

  return (
    <>
      <SEO {...settingsPageSeo} />
      <div className="mx-auto w-full max-w-(--page-max) px-4 sm:px-6 lg:px-8">
        <SectionStream
          sections={sections}
          navLabel="Admin navigation"
          navTestId="admin-sidebar-nav"
          toggleTestId="admin-sidebar-toggle"
          collapseStorageKey="tf:admin-sidebar-collapsed"
          header={
            <header className="grid gap-2">
              <h1 className="text-2xl font-semibold text-balance sm:text-3xl">
                Instance administration
              </h1>
              <p className="max-w-[62ch] text-muted-foreground">
                Everything this instance runs on, from who can sign in to what
                it stores. Scroll through it, or jump to a section.
              </p>
              {pageStatus ? (
                <StatusBadge variant="info">{pageStatus}</StatusBadge>
              ) : null}
            </header>
          }
        />
      </div>
    </>
  );
}

/** Spec 035: read when the section is reached, not with the page. */
function AccessSection() {
  const [settings, setSettings] = useState<InstanceAccessSettings | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    void getInstanceAccessSettings()
      .then((value) => {
        if (active) setSettings(value);
      })
      .catch(() => {
        if (active) setFailed(true);
      });
    return () => {
      active = false;
    };
  }, []);
  if (settings) {
    return <AccessPanel settings={settings} onPolicyChange={setSettings} />;
  }
  return failed ? (
    <StatusBadge variant="danger">Access settings did not load.</StatusBadge>
  ) : (
    <Loader label="Loading access settings" />
  );
}

function metricItems(data: AdminSettingsData) {
  return [
    {
      title: "Users",
      value: data.adminStats.totalUsers.toLocaleString(),
      subtitle: "Total accounts recorded in persisted auth state.",
      icon: "actors" as const,
      emphasis: "gold" as const,
    },
    {
      title: "Worlds",
      value: data.adminStats.totalWorlds.toLocaleString(),
      subtitle: "Durable worlds currently tracked in PostgreSQL.",
      icon: "worlds" as const,
      emphasis: "violet" as const,
    },
    {
      title: "Tokens",
      value: data.adminStats.totalWorldTokens.toLocaleString(),
      subtitle: "Every token row in the database, across all worlds.",
      icon: "tokens" as const,
      emphasis: "forest" as const,
    },
    {
      title: "Events",
      value: data.adminStats.totalWorldEvents.toLocaleString(),
      subtitle: "Every world event ever recorded, not a live rate.",
      icon: "spark" as const,
      emphasis: "gold" as const,
    },
    {
      title: "Policies",
      value: data.adminStats.totalPolicies.toLocaleString(),
      subtitle: "Permission rules currently stored in policy tables.",
      icon: "shield" as const,
      emphasis: "violet" as const,
    },
    {
      title: "Storage",
      value: `${(data.adminStats.diskUsageBytes / (1024 * 1024)).toFixed(1)} MB`,
      subtitle: "Approximate footprint under the configured data root.",
      icon: "inventory" as const,
      emphasis: "forest" as const,
    },
  ];
}
