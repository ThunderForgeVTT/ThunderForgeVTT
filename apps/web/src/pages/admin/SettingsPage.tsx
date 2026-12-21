import { lazy, useMemo, type ComponentType } from "react";
import { Navigate, useLocation } from "react-router-dom";
import {
  SectionStream,
  type StreamSection,
} from "@thunderforge/ui/section-stream/SectionStream.tsx";
import { SEO } from "@/components/seo/SEO";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import { lazyNamed } from "@thunderforge/ui/section-stream/lazyNamed.ts";
import type { SeoConfig } from "@/types/seo";
import { ADMIN_SECTIONS } from "./components/adminSections";
import { hiddenSections, type AdminFeature } from "@/api/adminFeatures";
import { FeatureSwitch } from "./features/FeatureSwitch";
import { useAdminFeatures } from "./features/useAdminFeatures";
import { useInstanceSettings } from "./useInstanceSettings";

/**
 * Spec 115 T008: one file and one download per section, fetched only when
 * the stream comes near it. Each section imports its own panels, so nothing
 * inside a section arrives late and hides the rest of it.
 */
const BODIES: Record<string, ComponentType> = {
  overview: lazyNamed(
    () => import("./overview/OverviewSection"),
    "OverviewSection",
  ),
  features: lazyNamed(
    () => import("./features/FeaturesSection"),
    "FeaturesSection",
  ),
  identity: lazyNamed(
    () => import("./sections/IdentitySection"),
    "IdentitySection",
  ),
  "sign-in": lazyNamed(
    () => import("./sections/SignInSection"),
    "SignInSection",
  ),
  mail: lazyNamed(() => import("./sections/MailSection"), "MailSection"),
  storage: lazyNamed(
    () => import("./sections/StorageSection"),
    "StorageSection",
  ),
  "image-generation": lazyNamed(
    () => import("./sections/ImageGenerationSection"),
    "ImageGenerationSection",
  ),
  assistants: lazyNamed(
    () => import("./sections/AssistantsSection"),
    "AssistantsSection",
  ),
  discord: lazyNamed(
    () => import("./sections/DiscordSection"),
    "DiscordSection",
  ),
  legal: lazyNamed(() => import("./sections/LegalSection"), "LegalSection"),
  moderation: lazy(retryImport(() => import("./ModerationReviewPage"))),
  "play-pauses": lazy(retryImport(() => import("./PlayPausesPage"))),
  integrations: lazyNamed(
    () => import("./sections/IntegrationsSection"),
    "IntegrationsSection",
  ),
  telemetry: lazyNamed(
    () => import("./sections/TelemetrySection"),
    "TelemetrySection",
  ),
  "all-settings": lazyNamed(
    () => import("./sections/AllSettingsSection"),
    "AllSettingsSection",
  ),
  other: lazyNamed(() => import("./sections/OtherSection"), "OtherSection"),
};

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
  discord:
    "The Discord companion: whether it is connected, the servers it is in, and the Discord application members link their accounts with.",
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
        const Body = BODIES[section.id];
        const feature = switchFor(features, section.id);
        return {
          id: section.id,
          href: section.to,
          label: section.label,
          icon: section.icon,
          navTestId: section.testId,
          description: DESCRIPTIONS[section.id],
          // FR-017a: a feature's switch is also where its settings are. The
          // body keeps one place in the tree whether or not the switch is
          // drawn, so the cards arriving never remount what is below them.
          render: () => (
            <div className="grid gap-4">
              {feature ? <FeatureSwitch feature={feature} /> : null}
              {Body ? <Body /> : null}
            </div>
          ),
        };
      }),
    [features, hidden, hasOther],
  );

  // A section whose feature is off has no address of its own: it lands on
  // the feature's card, which says so (contracts/admin-routes.md).
  const location = useLocation();
  const here = location.pathname.replace(/^\/admin\/?/, "");
  const hiddenBy = here ? hidden.get(here) : undefined;
  if (hiddenBy) {
    // A guided setup asked for by address goes with it, to the card.
    const guided = new URLSearchParams(location.search).get("guided");
    const extra = guided ? `&guided=${encodeURIComponent(guided)}` : "";
    return <Navigate to={`/admin/features?off=${hiddenBy}${extra}`} replace />;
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
            </header>
          }
        />
      </div>
    </>
  );
}
