import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";

const loaders = {
  login: () => import("@/pages/auth/LoginPage"),
  signup: () => import("@/pages/auth/RegisterPage"),
  oauthCallback: () => import("@/pages/auth/OAuthCallbackPage"),
  dmcaCompliance: () => import("@/pages/legal/DmcaCompliancePage"),
  operatorResponsibilities: () =>
    import("@/pages/legal/OperatorResponsibilitiesPage"),
  termsOfService: () => import("@/pages/legal/TermsOfServicePage"),
  privacyPolicy: () => import("@/pages/legal/PrivacyPolicyPage"),
  adminWelcome: () => import("@/pages/admin/AdminWelcomePage"),
  adminSettings: () => import("@/pages/admin/SettingsPage"),
  instanceGroupRedirect: () => import("@/pages/admin/InstanceGroupRedirect"),
  setup: () => import("@/pages/setup/SetupPage"),
  setupCallback: () => import("@/pages/setup/SetupCallbackPage"),
  welcome: () => import("@/pages/user/WelcomePage"),
  storageSettings: () => import("@/pages/user/StorageSettingsPage"),
  connectAssistant: () => import("@/pages/user/ConnectAssistantPage"),
  connections: () => import("@/pages/user/ConnectionsPage"),
  securitySettings: () => import("@/pages/user/SecuritySettingsPage"),
  standing: () => import("@/pages/user/StandingPage"),
  accountSettings: () => import("@/pages/user/AccountSettingsPage"),
  worldList: () => import("@/pages/world/WorldListPage"),
  createWorld: () => import("@/pages/world/CreateWorldPage"),
  worldFrame: () => import("@/layouts/world-frame/WorldFrame"),
  loreDestination: () => import("@/pages/world/lore/LoreDestinationPage"),
  loreTimeline: () => import("@/pages/world/lore/LoreTimelinePage"),
  loreGraph: () => import("@/pages/world/lore/LoreGraphPage"),
  loreRecaps: () => import("@/pages/world/lore/LoreRecapsPage"),
  npcsDestination: () => import("@/pages/world/destinations/NpcsPage"),
  itemsDestination: () => import("@/pages/world/destinations/ItemsPage"),
  abilitiesDestination: () =>
    import("@/pages/world/destinations/AbilitiesPage"),
  booksDestination: () => import("@/pages/world/destinations/BooksPage"),
  // Spec 126 US4: the world's rules coverage, Game Masters only.
  rulesCoverage: () => import("@/pages/world/rules/RulesCoveragePage"),
  objectives: () => import("@/pages/world/objectives/ObjectivesPage"),
  objectiveDetail: () => import("@/pages/world/objectives/ObjectiveDetailPage"),
  objectiveLog: () => import("@/pages/world/objectives/ObjectiveLogPage"),
  worldSections: () => import("@/pages/world/WorldSectionsPage"),
  worldWorkspace: () => import("@/pages/world/WorldPage"),
  worldStaging: () => import("@/pages/world/WorldStagingRoutePage"),
  worldSceneDetail: () => import("@/pages/world/scenes/SceneDetailRoutePage"),
  actorSelection: () => import("@/pages/world/ActorSelectionPage"),
  actorView: () => import("@/pages/world/actor/ActorDetailPage"),
  actorEdit: () => import("@/pages/world/actor/ActorDetailPage"),
  actorImport: () => import("@/pages/world/actor/import/SheetImportPage"),
  loreEntryView: () => import("@/pages/world/lore/LoreEntryDetailPage"),
  loreEntryEdit: () => import("@/pages/world/lore/LoreEntryDetailPage"),
  loreEntryHistory: () => import("@/pages/world/lore/LoreRevisionHistory"),
  sharedActor: () => import("@/pages/actor-share/SharedActorPage"),
  abilityView: () => import("@/pages/world/ability/AbilityDetailPage"),
  abilityEdit: () => import("@/pages/world/ability/AbilityDetailPage"),
  sharedAbility: () => import("@/pages/ability-share/SharedAbilityPage"),
  itemView: () => import("@/pages/world/item/ItemDetailPage"),
  itemEdit: () => import("@/pages/world/item/ItemDetailPage"),
  sharedItem: () => import("@/pages/item-share/SharedItemPage"),
  instanceInvite: () => import("@/pages/invite/InstanceInvitePage"),
  sharedCollection: () =>
    import("@/pages/collection-share/SharedCollectionPage"),
  worldCollections: () =>
    import("@/pages/world-collections/WorldCollectionsPage"),
  joinWorld: () => import("@/pages/world/JoinWorldPage"),
  // Spec 123 US4: where a Discord invite's button leads.
  discordJoin: () => import("@/pages/join/DiscordJoinPage"),
  status: () => import("@/pages/status/StatusPage"),
  notFound: () => import("@/pages/not-found/NotFoundPage"),
} as const;

/** Every page, each download retried on a dropped connection. */
export const pageLoaders = retried(loaders);

function retried<T extends Record<string, () => Promise<unknown>>>(
  table: T,
): T {
  return Object.fromEntries(
    Object.entries(table).map(([name, load]) => [name, retryImport(load)]),
  ) as T;
}

export type PrefetchablePage = keyof typeof pageLoaders;

export function prefetchPage(page: PrefetchablePage): void {
  void pageLoaders[page]();
}

export function schedulePagePrefetch(pages: readonly PrefetchablePage[]): void {
  if (typeof window === "undefined") {
    return;
  }

  const run = () => {
    pages.forEach(prefetchPage);
  };

  const requestIdle = (
    window as Window & {
      requestIdleCallback?: (callback: () => void) => number;
    }
  ).requestIdleCallback;

  if (requestIdle) {
    requestIdle(run);
    return;
  }

  window.setTimeout(run, 350);
}
