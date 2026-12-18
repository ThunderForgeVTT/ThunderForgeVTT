import { lazy, Suspense, type ReactNode } from "react";
import { Navigate, Route, Routes, useLocation } from "react-router-dom";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { EngineLoader } from "@/components/engine/EngineLoader";
import type { HeaderNavItem } from "@/components/navigation/AppHeader";
import { useAuth } from "@/hooks/useAuth";
import { usePlayPauseRedirect } from "@/hooks/usePlayPauseRedirect";
import { MainLayout } from "@/layouts/main-layout/MainLayout";
import type { SetupStatus } from "@/types/auth";
import { ADMIN_SECTIONS } from "@/pages/admin/components/adminSections";
import { pageLoaders } from "./pageLoaders";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";

const LoginPage = lazy(pageLoaders.login);
const RegisterPage = lazy(pageLoaders.signup);
const OAuthCallbackPage = lazy(pageLoaders.oauthCallback);
const DmcaCompliancePage = lazy(pageLoaders.dmcaCompliance);
const TermsOfServicePage = lazy(pageLoaders.termsOfService);
const PrivacyPolicyPage = lazy(pageLoaders.privacyPolicy);
const OperatorResponsibilitiesPage = lazy(pageLoaders.operatorResponsibilities);
const AdminSettingsPage = lazy(pageLoaders.adminSettings);
const InstanceGroupRedirect = lazy(pageLoaders.instanceGroupRedirect);
const SetupPage = lazy(pageLoaders.setup);
const SetupCallbackPage = lazy(pageLoaders.setupCallback);
const WelcomePage = lazy(pageLoaders.welcome);
const WorldListPage = lazy(pageLoaders.worldList);
const CreateWorldPage = lazy(pageLoaders.createWorld);
const WorldFrame = lazy(pageLoaders.worldFrame);
const LoreDestinationPage = lazy(pageLoaders.loreDestination);
const LoreTimelinePage = lazy(pageLoaders.loreTimeline);
const LoreGraphPage = lazy(pageLoaders.loreGraph);
const LoreRecapsPage = lazy(pageLoaders.loreRecaps);
const NpcsPage = lazy(pageLoaders.npcsDestination);
const ItemsPage = lazy(pageLoaders.itemsDestination);
const AbilitiesPage = lazy(pageLoaders.abilitiesDestination);
const BooksPage = lazy(pageLoaders.booksDestination);
const ObjectivesPage = lazy(pageLoaders.objectives);
const ObjectiveDetailPage = lazy(pageLoaders.objectiveDetail);
const ObjectiveLogPage = lazy(pageLoaders.objectiveLog);
const WorldSectionsPage = lazy(pageLoaders.worldSections);
const WorldPage = lazy(pageLoaders.worldWorkspace);
const WorldStagingRoutePage = lazy(pageLoaders.worldStaging);
/*
  Spec 031 (T068, FR-035): the compendium's own authoring pages. Declared here
  rather than in `pageLoaders` because nothing prefetches them — they are
  reached by a deliberate click on "New NPC"/"New item", not by hovering a nav
  item, which is what that registry exists to serve.
*/
const NpcEditorPage = lazy(
  retryImport(() => import("@/pages/world/compendium/NpcEditorPage")),
);
const ItemEditorPage = lazy(
  retryImport(() => import("@/pages/world/compendium/ItemEditorPage")),
);
/*
  Spec 051: where a paused world's table is sent, and where an operator pauses
  one. Not in `pageLoaders` for the same reason as the editors above: nothing
  prefetches them. The notice is reached by a pause, not by a nav item.
*/
const PlayPausedPage = lazy(
  retryImport(() => import("@/pages/world/PlayPausedPage")),
);
const SceneDetailRoutePage = lazy(pageLoaders.worldSceneDetail);
const ActorSelectionPage = lazy(pageLoaders.actorSelection);
const ActorDetailPage = lazy(pageLoaders.actorView);
const SheetImportPage = lazy(pageLoaders.actorImport);
const LoreEntryDetailPage = lazy(pageLoaders.loreEntryView);
const LoreRevisionHistory = lazy(pageLoaders.loreEntryHistory);
const SharedActorPage = lazy(pageLoaders.sharedActor);
const AbilityDetailPage = lazy(pageLoaders.abilityView);
const SharedAbilityPage = lazy(pageLoaders.sharedAbility);
const ItemDetailPage = lazy(pageLoaders.itemView);
const SharedItemPage = lazy(pageLoaders.sharedItem);
const SharedCollectionPage = lazy(pageLoaders.sharedCollection);
const InstanceInvitePage = lazy(pageLoaders.instanceInvite);
const WorldCollectionsPage = lazy(pageLoaders.worldCollections);
const StorageSettingsPage = lazy(pageLoaders.storageSettings);
const ConnectAssistantPage = lazy(pageLoaders.connectAssistant);
const ConnectionsPage = lazy(pageLoaders.connections);
const FeedbackSettingsPage = lazy(
  retryImport(() => import("@/pages/user/FeedbackSettingsPage")),
);
/*
  Spec 049 US3 / spec 050 US1: the account's own shelf. Declared here rather
  than in `pageLoaders` for the reason the compendium editors are — nothing
  prefetches it, because it is reached by a deliberate visit rather than by
  hovering a nav item.
*/
const LibraryPage = lazy(
  retryImport(() => import("@/pages/library/LibraryPage")),
);
const SecuritySettingsPage = lazy(pageLoaders.securitySettings);
const StandingPage = lazy(pageLoaders.standing);
const AccountSettingsPage = lazy(pageLoaders.accountSettings);
const JoinWorldPage = lazy(pageLoaders.joinWorld);
const NotFoundPage = lazy(pageLoaders.notFound);

interface AppRoutesProps {
  setupStatus: SetupStatus;
  onSetupStatusRefresh: () => Promise<SetupStatus>;
}

function renderLazyPage(page: ReactNode, label: string) {
  return (
    <Suspense fallback={<Loader fullScreen label={label} />}>{page}</Suspense>
  );
}

/**
 * A page inside a world's frame (spec 105): its loader sits where the page
 * goes, and the frame around it stays, rather than covering the screen.
 */
function renderFramePage(page: ReactNode, label: string) {
  return <Suspense fallback={<Loader label={label} />}>{page}</Suspense>;
}

/**
 * The play route's own fallback, which is the engine loader rather than the
 * generic one.
 *
 * A playtest found two loading indicators for a single wait: this route's
 * chunk loads behind a full-screen "Loading world workspace" spinner, and then
 * `WorldPage` mounts and immediately shows `EngineLoader` — a different
 * spinner, differently worded, differently placed. One wait, two affordances,
 * and the swap between them reads as something having gone wrong and restarted.
 *
 * Rendering the same component in both places makes the transition invisible:
 * the indeterminate loader simply gains real byte progress once the engine
 * starts fetching. Spec 031 FR-041 — at most one loading indicator visible at
 * any moment — is about what the user perceives, not about how many components
 * happen to be mounted.
 *
 * `progress: null` is the indeterminate state the component already handles
 * (FR-030: no Content-Length means no honest percentage, so it shows none
 * rather than inventing one). That is exactly right here — nothing has begun
 * downloading yet.
 */
function renderPlayRoute(page: ReactNode) {
  return (
    <Suspense
      fallback={
        <div className="flex min-h-screen w-full items-center justify-center">
          <EngineLoader progress={null} error={null} />
        </div>
      }
    >
      {page}
    </Suspense>
  );
}

/** The one page a disabled account may reach (spec 039 FR-031). */
const STANDING_PATH = "/settings/standing";

function RequireAuthenticated({ children }: { children: ReactNode }) {
  const location = useLocation();
  const { isAuthenticated, isDisabled, isLoading } = useAuth();

  if (isLoading) {
    return <Loader fullScreen label="Restoring session" />;
  }

  if (!isAuthenticated) {
    const returnTo = `${location.pathname}${location.search}${location.hash}`;
    return (
      <Navigate
        to={`/login?returnTo=${encodeURIComponent(returnTo)}`}
        replace
      />
    );
  }

  // Spec 039 US7: a disabled account can download its data and appeal —
  // both on the standing page — and nothing else. Anywhere else would be a
  // page of refusals, so it is sent where its remedies are.
  if (isDisabled && location.pathname !== STANDING_PATH) {
    return <Navigate to={STANDING_PATH} replace />;
  }

  return <>{children}</>;
}

function RequireAdmin({ children }: { children: ReactNode }) {
  const location = useLocation();
  const { isAdmin, isAuthenticated, isLoading } = useAuth();

  if (isLoading) {
    return <Loader fullScreen label="Restoring session" />;
  }

  if (!isAuthenticated) {
    const returnTo = `${location.pathname}${location.search}${location.hash}`;
    return (
      <Navigate
        to={`/login?returnTo=${encodeURIComponent(returnTo)}`}
        replace
      />
    );
  }

  if (!isAdmin) {
    return <Navigate to="/welcome" replace />;
  }

  return <>{children}</>;
}

/** Spec 008 (US2, FR-012): mirrors LoginView.tsx's/RegisterPage.tsx's own
 * `redirectTarget` helper. Without this, an already-authenticated visitor
 * who transiently lands on `/login?returnTo=/join/xyz` (e.g. JoinWorldPage
 * redirecting there before its own `isAuthenticated` read has caught up
 * with a just-completed login/register) gets bounced to `authenticatedHome`
 * unconditionally, silently dropping the invite code they were mid-way
 * through redeeming. */
/** Spec 115: GitHub applications went to Integrations, the rest to Sign-in. */
function ConfigurationRedirect() {
  const { hash } = useLocation();
  return hash === "#github-applications" ? (
    <Navigate to="/admin/integrations#github-applications" replace />
  ) : (
    <Navigate to="/admin/sign-in" replace />
  );
}

function returnToFromSearch(search: string): string | null {
  const params = new URLSearchParams(search);
  const returnTo = params.get("returnTo");
  return returnTo && returnTo.startsWith("/") ? returnTo : null;
}

export default function AppRoutes({
  setupStatus,
  onSetupStatusRefresh,
}: AppRoutesProps) {
  const { isAdmin, isAuthenticated, isLoading, redirectAfterLogin } = useAuth();
  const location = useLocation();
  // Spec 051: a pause from any page lands on the notice.
  usePlayPauseRedirect();
  const setupRequired = setupStatus.setup_required;

  if (!setupRequired && isLoading) {
    return <Loader fullScreen label="Restoring session" />;
  }

  const authenticatedHome = redirectAfterLogin();
  const publicHome =
    isAuthenticated && !isLoading ? authenticatedHome : "/login";

  const navItems: readonly HeaderNavItem[] = setupRequired
    ? [{ to: "/setup", label: "Setup", prefetch: "setup", icon: "settings" }]
    : isAuthenticated && isAdmin
      ? [
          {
            to: "/admin",
            label: "Admin",
            prefetch: "adminSettings",
            icon: "crown",
          },
          {
            to: "/worlds",
            label: "Worlds",
            prefetch: "worldList",
            icon: "worlds",
          },
        ]
      : isAuthenticated
        ? [
            {
              to: "/welcome",
              label: "Welcome",
              prefetch: "welcome",
              icon: "scene",
            },
            {
              to: "/worlds",
              label: "Worlds",
              prefetch: "worldList",
              icon: "worlds",
            },
          ]
        : [
            { to: "/login", label: "Login", prefetch: "login", icon: "shield" },
            {
              to: "/register",
              label: "Register",
              prefetch: "signup",
              icon: "quill",
            },
          ];

  return (
    <Routes>
      <Route
        element={
          <MainLayout
            brandHref={
              setupRequired
                ? "/setup"
                : isAuthenticated
                  ? authenticatedHome
                  : "/login"
            }
            navItems={navItems}
          />
        }
      >
        <Route
          index
          element={
            <Navigate to={setupRequired ? "/setup" : publicHome} replace />
          }
        />
        <Route
          path="/setup/:code"
          element={
            setupRequired ? (
              renderLazyPage(
                <SetupPage
                  setupStatus={setupStatus}
                  onSetupComplete={onSetupStatusRefresh}
                />,
                "Loading setup workspace",
              )
            ) : (
              <Navigate to={publicHome} replace />
            )
          }
        />
        <Route
          path="/setup"
          element={
            setupRequired ? (
              renderLazyPage(
                <SetupPage
                  setupStatus={setupStatus}
                  onSetupComplete={onSetupStatusRefresh}
                />,
                "Loading setup workspace",
              )
            ) : (
              <Navigate to={publicHome} replace />
            )
          }
        />
        <Route
          path="/setup/callback"
          element={
            setupRequired ? (
              renderLazyPage(
                <SetupCallbackPage onSetupComplete={onSetupStatusRefresh} />,
                "Finishing setup",
              )
            ) : (
              <Navigate to={publicHome} replace />
            )
          }
        />
        <Route
          path="/login"
          element={
            setupRequired ? (
              <Navigate to="/setup" replace />
            ) : isAuthenticated ? (
              <Navigate
                to={returnToFromSearch(location.search) ?? authenticatedHome}
                replace
              />
            ) : (
              renderLazyPage(<LoginPage />, "Loading login screen")
            )
          }
        />
        <Route
          path="/register"
          element={
            setupRequired ? (
              <Navigate to="/setup" replace />
            ) : isAuthenticated ? (
              <Navigate
                to={returnToFromSearch(location.search) ?? authenticatedHome}
                replace
              />
            ) : (
              renderLazyPage(<RegisterPage />, "Loading registration screen")
            )
          }
        />
        <Route path="/signup" element={<Navigate to="/register" replace />} />
        <Route
          path="/oauth/callback/:providerKey"
          element={renderLazyPage(
            <OAuthCallbackPage />,
            "Completing OAuth sign-in",
          )}
        />
        {/*
          Spec 026 (T033, FR-009a). **Deliberately outside `RequireAuthenticated`.**

          So are the other three share routes — `/shared/actor/:code`,
          `/shared/ability/:code`, `/shared/item/:code` — since ADR-071 closed
          FR-009e. Wrapping any of the four is the obvious mistake to make
          here: it would send the person the link was sent to a login screen
          instead of the content, which is the feature. A resolver that answers
          anonymously behind a route that redirects to login is the same wall
          in a different place.
        */}
        {/*
          Spec 035 (FR-016). **Deliberately outside `RequireAuthenticated`**,
          for the same reason the share routes below are: the person holding
          this link has no account yet, and a redemption page behind a login
          wall admits nobody — which is the whole feature.
        */}
        <Route
          path="/invite/:code"
          element={renderLazyPage(
            <InstanceInvitePage />,
            "Loading your invitation",
          )}
        />
        <Route
          path="/collection/:shareCode"
          element={renderLazyPage(
            <SharedCollectionPage />,
            "Loading shared collection",
          )}
        />
        <Route
          path="/legal/dmca"
          element={renderLazyPage(
            <DmcaCompliancePage />,
            "Loading DMCA policy",
          )}
        />
        <Route
          path="/legal/terms"
          element={renderLazyPage(
            <TermsOfServicePage />,
            "Loading terms of service",
          )}
        />
        <Route
          path="/legal/privacy"
          element={renderLazyPage(
            <PrivacyPolicyPage />,
            "Loading privacy policy",
          )}
        />
        {/* Spec 039 FR-045: readable without an account or a repository. */}
        <Route
          path="/legal/operator"
          element={renderLazyPage(
            <OperatorResponsibilitiesPage />,
            "Loading operator responsibilities",
          )}
        />
        {/* The admin portal is one scrolling page (`SectionStream`): every
            section keeps its address, and they are children of one route so
            moving between them, by scrolling or by the nav, keeps the page
            mounted. The aliases redirect into it as before. */}
        <Route
          path="/admin"
          element={
            <RequireAdmin>
              {renderLazyPage(
                <AdminSettingsPage />,
                "Loading instance administration",
              )}
            </RequireAdmin>
          }
        >
          <Route index element={null} />
          {ADMIN_SECTIONS.filter((section) => section.to !== "/admin").map(
            (section) => (
              <Route
                key={section.id}
                path={section.to.slice("/admin/".length)}
                element={null}
              />
            ),
          )}
        </Route>
        {/* Spec 115: old addresses land where their content moved. */}
        <Route
          path="/admin/welcome"
          element={<Navigate to="/admin" replace />}
        />
        <Route
          path="/admin/settings"
          element={<Navigate to="/admin" replace />}
        />
        <Route
          path="/admin/analytics"
          element={<Navigate to="/admin" replace />}
        />
        <Route
          path="/admin/readiness"
          element={<Navigate to="/admin#readiness" replace />}
        />
        <Route
          path="/admin/oauth"
          element={<Navigate to="/admin/sign-in" replace />}
        />
        <Route
          path="/admin/system"
          element={<Navigate to="/admin/sign-in" replace />}
        />
        <Route
          path="/admin/security"
          element={<Navigate to="/admin/sign-in" replace />}
        />
        <Route
          path="/admin/access"
          element={<Navigate to="/admin/sign-in" replace />}
        />
        <Route
          path="/admin/configuration"
          element={<ConfigurationRedirect />}
        />
        <Route
          path="/admin/instance"
          element={
            <RequireAdmin>
              {renderLazyPage(
                <InstanceGroupRedirect />,
                "Finding that setting",
              )}
            </RequireAdmin>
          }
        />
        <Route
          path="/welcome"
          element={
            <RequireAuthenticated>
              {isAdmin ? (
                <Navigate to="/admin" replace />
              ) : (
                renderLazyPage(<WelcomePage />, "Loading welcome page")
              )}
            </RequireAuthenticated>
          }
        />
        <Route
          path="/worlds"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<WorldListPage />, "Loading world archive")}
            </RequireAuthenticated>
          }
        />
        {/*
          Spec 050 US1: a person's library, and only their own. There is no
          account id in the path and none in anything the page asks for — the
          shelf is whoever is signed in, which is what makes 049 FR-028's
          "from their own panel" true on an account-level surface.
        */}
        <Route
          path="/library"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<LibraryPage />, "Loading your library")}
            </RequireAuthenticated>
          }
        />
        <Route
          path="/library/:compendiumId"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<LibraryPage />, "Loading your library")}
            </RequireAuthenticated>
          }
        />
        <Route
          path="/worlds/create"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<CreateWorldPage />, "Loading world creation")}
            </RequireAuthenticated>
          }
        />
        {/*
          Spec 105 US1: one frame around every page of a world (`WorldFrame`).
          Its home is one page of sections (`WorldSectionsPage`): each child
          of the pathless route is an address the page scrolls to, so moving
          between them keeps the page mounted. Play and join are outside the
          frame: play is the whole screen.
        */}
        {/*
          Spec 051 US1: outside the playfield, inside the ordinary layout, and
          outside the world's frame (spec 105), so the notice is the first
          thing on even a small screen. The header is how it goes elsewhere.
        */}
        <Route
          path="/world/:id/paused"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<PlayPausedPage />, "Loading play status")}
            </RequireAuthenticated>
          }
        />
        <Route
          path="/world/:id"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<WorldFrame />, "Opening the world")}
            </RequireAuthenticated>
          }
        >
          <Route
            element={renderLazyPage(<WorldSectionsPage />, "Loading the world")}
          >
            <Route index element={null} />
            <Route path="scenes" element={null} />
            <Route path="players" element={null} />
            <Route path="compendium" element={null} />
            <Route path="settings/system" element={null} />
            {/* Spec 105 US3: a player's home leads with their character;
                the table's overview and what they carry have their own. */}
            <Route path="overview" element={null} />
            <Route path="carry" element={null} />
          </Route>
          {/* Spec 105 US6: the compendium's kinds, each with its own page. */}
          <Route
            path="npcs"
            element={renderFramePage(<NpcsPage />, "Loading NPCs")}
          />
          <Route
            path="items"
            element={renderFramePage(<ItemsPage />, "Loading items")}
          />
          <Route
            path="abilities"
            element={renderFramePage(<AbilitiesPage />, "Loading abilities")}
          />
          <Route
            path="books"
            element={renderFramePage(<BooksPage />, "Loading books")}
          />
          {/* Spec 105 US2: the lore's own page. */}
          <Route
            path="lore"
            element={renderFramePage(<LoreDestinationPage />, "Loading lore")}
          />
          {/* Spec 108 (US5): the world's history in order. */}
          <Route
            path="lore/timeline"
            element={renderFramePage(
              <LoreTimelinePage />,
              "Loading the timeline",
            )}
          />
          {/* Spec 113 (US3): how the world's lore is related. */}
          <Route
            path="lore/graph"
            element={renderFramePage(<LoreGraphPage />, "Loading the graph")}
          />
          {/* Spec 108 (US5): each session's recap. */}
          <Route
            path="lore/recaps"
            element={renderFramePage(<LoreRecapsPage />, "Loading recaps")}
          />
          {/* Spec 106: the world's objectives, and one objective. */}
          <Route
            path="objectives"
            element={renderLazyPage(<ObjectivesPage />, "Loading objectives")}
          />
          <Route
            path="objectives/log"
            element={renderLazyPage(<ObjectiveLogPage />, "Loading the log")}
          />
          <Route
            path="objectives/:objectiveId"
            element={renderLazyPage(
              <ObjectiveDetailPage />,
              "Loading objective",
            )}
          />
          {/* Spec 100 US2: staging is the overview now; the old address redirects. */}
          <Route
            path="staging"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<WorldStagingRoutePage />, "Loading the world")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="actor-select"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <ActorSelectionPage />,
                  "Loading Actor Selection",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="collections"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <WorldCollectionsPage />,
                  "Loading collections",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="compendium/npc/new"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<NpcEditorPage mode="create" />, "Loading NPC")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="compendium/npc/:actorId/edit"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<NpcEditorPage mode="edit" />, "Loading NPC")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="compendium/item/new"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <ItemEditorPage mode="create" />,
                  "Loading item",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="compendium/item/:itemId/edit"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<ItemEditorPage mode="edit" />, "Loading item")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="scenes/:sceneId"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<SceneDetailRoutePage />, "Loading scene")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="actor/:actorId/view"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <ActorDetailPage mode="view" />,
                  "Loading actor",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="actor/:actorId/edit"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <ActorDetailPage mode="edit" />,
                  "Loading actor",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="actor/:actorId/import"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<SheetImportPage />, "Loading actor")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="lore/:slug/view"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <LoreEntryDetailPage mode="view" />,
                  "Loading lore entry",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="lore/:slug/edit"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <LoreEntryDetailPage mode="edit" />,
                  "Loading lore entry",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="lore/:slug/history"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <LoreRevisionHistory />,
                  "Loading revision history",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="ability/:abilityId/view"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <AbilityDetailPage mode="view" />,
                  "Loading ability",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="ability/:abilityId/edit"
            element={
              <RequireAuthenticated>
                {renderLazyPage(
                  <AbilityDetailPage mode="edit" />,
                  "Loading ability",
                )}
              </RequireAuthenticated>
            }
          />
          <Route
            path="item/:itemId/view"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<ItemDetailPage mode="view" />, "Loading item")}
              </RequireAuthenticated>
            }
          />
          <Route
            path="item/:itemId/edit"
            element={
              <RequireAuthenticated>
                {renderLazyPage(<ItemDetailPage mode="edit" />, "Loading item")}
              </RequireAuthenticated>
            }
          />
        </Route>
        <Route
          path="/shared/actor/:code"
          element={renderLazyPage(<SharedActorPage />, "Loading shared actor")}
        />
        <Route
          path="/shared/ability/:code"
          element={renderLazyPage(
            <SharedAbilityPage />,
            "Loading shared ability",
          )}
        />
        <Route
          path="/shared/item/:code"
          element={renderLazyPage(<SharedItemPage />, "Loading shared item")}
        />
        {/*
          Spec 028 US5. Any signed-in user, not just an admin: the cache is on
          their own machine and the disk space is theirs to reclaim.
        */}
        {/*
          Spec 107 US3. Where the authorisation server sends a person to
          consent to an assistant; signing in first returns here with the
          request id.
        */}
        <Route
          path="/connect/assistant"
          element={
            <RequireAuthenticated>
              {renderLazyPage(
                <ConnectAssistantPage />,
                "Loading the assistant's request",
              )}
            </RequireAuthenticated>
          }
        />
        {/*
          Spec 114. Everything connected to the account, a section per kind.
          The assistants (spec 107) and local AI suite (spec 112) pages it
          replaced redirect to their sections, replacing the old address in
          history so Back does not bounce (FR-007). Signed out, the sign-in
          returns to the old address, which then redirects.
        */}
        <Route
          path="/settings/connections"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<ConnectionsPage />, "Loading your connections")}
            </RequireAuthenticated>
          }
        />
        <Route
          path="/settings/assistants"
          element={
            <RequireAuthenticated>
              <Navigate to="/settings/connections#assistants" replace />
            </RequireAuthenticated>
          }
        />
        <Route
          path="/settings/local-ai"
          element={
            <RequireAuthenticated>
              <Navigate to="/settings/connections#local-ai" replace />
            </RequireAuthenticated>
          }
        />
        <Route
          path="/settings/storage"
          element={
            <RequireAuthenticated>
              {renderLazyPage(
                <StorageSettingsPage />,
                "Loading storage settings",
              )}
            </RequireAuthenticated>
          }
        />
        {/*
          Spec 041 US1 (FR-001). The account holder's own security screen, not
          /admin/security: that one is the instance-wide policy switch and
          belongs to an admin. Enrolling a second factor is something every
          signed-in person must be able to do for themselves, and before this
          route the only way to do it was to post JSON at the API by hand.
        */}
        {/* Spec 037 US5: what this account has reported, and what became of
            it. Its own page rather than a card on the security screen — those
            answer different questions. */}
        <Route
          path="/settings/feedback"
          element={
            <RequireAuthenticated>
              {renderLazyPage(
                <FeedbackSettingsPage />,
                "Loading your feedback",
              )}
            </RequireAuthenticated>
          }
        />
        <Route
          path="/settings/security"
          element={
            <RequireAuthenticated>
              {renderLazyPage(
                <SecuritySettingsPage />,
                "Loading account security",
              )}
            </RequireAuthenticated>
          }
        />
        {/* Spec 074 FR-001: export, deletion and sign-out, under the account. */}
        <Route
          path="/settings/account"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<AccountSettingsPage />, "Loading your account")}
            </RequireAuthenticated>
          }
        />
        {/* Spec 039 US5 (FR-029): where a person stands, at any time. */}
        <Route
          path="/settings/standing"
          element={
            <RequireAuthenticated>
              {renderLazyPage(<StandingPage />, "Loading your standing")}
            </RequireAuthenticated>
          }
        />
        <Route
          path="*"
          element={renderLazyPage(
            <NotFoundPage setupRequired={setupRequired} />,
            "Loading page",
          )}
        />
      </Route>
      <Route
        path="/world/:id/play"
        element={
          <RequireAuthenticated>
            {renderPlayRoute(<WorldPage />)}
          </RequireAuthenticated>
        }
      />
      <Route
        path="/join/:code"
        element={
          <RequireAuthenticated>
            {renderLazyPage(<JoinWorldPage />, "Loading campaign preview")}
          </RequireAuthenticated>
        }
      />
    </Routes>
  );
}
