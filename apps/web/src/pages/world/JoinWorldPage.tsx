import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { GraphQLRequestError, postGraphQL } from "@/api/graphqlClient";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { useAuth } from "@/hooks/useAuth";
import type { SeoConfig } from "@/types/seo";
import { AppFooter } from "@/components/navigation/AppFooter";
import { joinRefusalOf, type JoinRefusal } from "@/pages/world/joinRefusal";
import { joinOutcomeOf, recordJoin } from "@/telemetry/firstSession";

/** Spec 088 (FR-008): a refusal the server named, or `null`. */
function refusalOf(error: unknown): JoinRefusal | null {
  if (!(error instanceof GraphQLRequestError)) return null;
  return joinRefusalOf(error.codes, error.errors[0] ?? error.message);
}

/** Spec 088's `world_link.join` for a refusal; other failures go uncounted. */
function recordRefusal(refusal: JoinRefusal | null): void {
  const outcome = refusal ? joinOutcomeOf(refusal.kind) : undefined;
  if (outcome) recordJoin(outcome);
}

interface WorldInfo {
  id: string;
  name: string;
  description?: string;
}

/** What the invite lookup answers with, in the one place it is described. */
interface JoinResponse {
  world: WorldInfo;
  alreadyMember: boolean;
}

export const joinWorldPageSeo: SeoConfig = {
  title: "Join Campaign",
  description: "Accept an invite and join a campaign in ThunderForge VTT.",
  canonicalPath: "/join",
  noindex: true,
};

/**
 * JoinWorldPage handles joining a world via an invite code.
 *
 * Flow:
 * 1. Extract invite code from URL (/join/:code)
 * 2. Fetch world info to display preview
 * 3. Show world name, description, and join button
 * 4. On join click: call joinWorld(code) mutation
 * 5. On success: redirect to world dashboard
 * 6. On error: show error message
 *
 * Spec 088 (FR-008, FR-009): a signed-out visitor is sent to sign in and
 * shown nothing of the world. A signed-in one reads why a dead link admits
 * no one before any Join button, and a member reads that they are already
 * in the world.
 */
export default function JoinWorldPage() {
  const navigate = useNavigate();
  const { code = "" } = useParams();
  const { isAuthenticated, isLoading: authLoading } = useAuth();
  const [worldState, setWorldState] = useState<
    Omit<JoinResponse, "world"> & {
      world: WorldInfo | null;
      status: string | null;
      refusal: JoinRefusal | null;
      isLoading: boolean;
    }
  >({
    world: null,
    alreadyMember: false,
    status: null,
    refusal: null,
    isLoading: true,
  });
  const [isJoining, setIsJoining] = useState(false);

  // When not authenticated, redirect to login
  useEffect(() => {
    if (!authLoading && !isAuthenticated) {
      recordJoin("signed_out");
      navigate(`/login?returnTo=${encodeURIComponent(`/join/${code}`)}`);
    }
  }, [authLoading, isAuthenticated, code, navigate]);

  // Fetch world info on mount
  useEffect(() => {
    if (!isAuthenticated || !code) return;

    let active = true;

    const fetchWorld = async () => {
      try {
        const data = await postGraphQL<
          Omit<JoinResponse, "world"> & { worldByInviteCode: WorldInfo }
        >(
          `
            query worldByInviteCode($code: String!) {
              worldByInviteCode(code: $code) {
                id
                name
                description
              }
              alreadyMember(code: $code)
            }
          `,
          { code },
        );

        if (active) {
          if (data.alreadyMember) recordJoin("already_member");
          setWorldState({
            world: data.worldByInviteCode,
            alreadyMember: data.alreadyMember,
            status: null,
            refusal: null,
            isLoading: false,
          });
        }
      } catch (error) {
        if (active) {
          const refusal = refusalOf(error);
          recordRefusal(refusal);
          setWorldState({
            world: null,
            alreadyMember: false,
            status: refusal
              ? null
              : error instanceof Error
                ? error.message
                : "Failed to load campaign.",
            refusal,
            isLoading: false,
          });
        }
      }
    };

    void fetchWorld();

    return () => {
      active = false;
    };
  }, [isAuthenticated, code]);

  const handleJoin = async () => {
    try {
      setIsJoining(true);

      await postGraphQL(
        `
          mutation joinWorld($input: JoinWorldInput!) {
            joinWorld(input: $input) {
              id
              role
            }
          }
        `,
        { input: { inviteCode: code } },
      );

      recordJoin("joined");
      // Redirect to world dashboard
      if (worldState.world) {
        navigate(`/world/${worldState.world.id}`);
      }
    } catch (error) {
      const refusal = refusalOf(error);
      recordRefusal(refusal);
      setWorldState((current) =>
        refusal?.kind === "ALREADY_MEMBER"
          ? { ...current, alreadyMember: true }
          : {
              ...current,
              refusal,
              status: refusal
                ? null
                : error instanceof Error
                  ? error.message
                  : "Failed to join campaign.",
            },
      );
      setIsJoining(false);
    }
  };

  const isLoading = authLoading || worldState.isLoading;

  if (authLoading) {
    return <Loader fullScreen label="Checking authentication" />;
  }

  if (!isAuthenticated) {
    return null; // Will redirect in useEffect
  }

  if (isLoading) {
    return <Loader fullScreen label="Loading campaign preview" />;
  }

  const world = worldState.world;

  return (
    <>
      <SEO
        {...joinWorldPageSeo}
        title={
          world ? `Join ${world.name} | ThunderForge` : joinWorldPageSeo.title
        }
      />
      <Container>
        <main className="grid min-h-[60vh] place-items-center py-16">
          {worldState.refusal &&
          worldState.refusal.kind !== "ALREADY_MEMBER" ? (
            <Card
              surface="stone"
              className="grid w-full max-w-lg gap-4 p-6 text-center"
              data-testid="join-refusal"
              data-refusal={worldState.refusal.kind}
            >
              <h1 className="text-2xl font-semibold">
                {worldState.refusal.heading}
              </h1>
              <p className="text-muted-foreground">
                {worldState.refusal.message}
              </p>
              <Button onClick={() => navigate("/worlds")}>
                Return to my campaigns
              </Button>
            </Card>
          ) : worldState.status || !world ? (
            <Card
              surface="stone"
              className="grid w-full max-w-lg gap-4 p-6 text-center"
            >
              {worldState.status ? (
                <StatusBadge variant="danger">{worldState.status}</StatusBadge>
              ) : null}
              <h1 className="text-2xl font-semibold">
                This link could not be opened
              </h1>
              <p className="text-muted-foreground">
                Try again in a moment, or ask your GM for a new link.
              </p>
              <Button onClick={() => navigate("/worlds")}>
                Return to my campaigns
              </Button>
            </Card>
          ) : worldState.alreadyMember ? (
            <Card surface="leather" className="grid w-full max-w-lg gap-4 p-6">
              <div>
                <h1 className="text-2xl font-semibold">{world.name}</h1>
                <p className="text-muted-foreground">
                  You&apos;re already in this world.
                </p>
              </div>
              <p className="text-muted-foreground">
                {world.description ?? "A shared realm awaits your return."}
              </p>
              <div className="flex flex-wrap gap-3">
                <Button onClick={() => navigate(`/world/${world.id}`)}>
                  Enter campaign
                </Button>
                <Button variant="secondary" onClick={() => navigate("/worlds")}>
                  Back to campaigns
                </Button>
              </div>
            </Card>
          ) : (
            <Card surface="leather" className="grid w-full max-w-lg gap-4 p-6">
              <div>
                <h1 className="text-2xl font-semibold">{world.name}</h1>
                <p className="text-muted-foreground">Campaign Invitation</p>
              </div>
              <p className="text-muted-foreground">
                {world.description ?? "A shared realm awaits your arrival."}
              </p>
              <div className="flex flex-wrap gap-3">
                <Button
                  onClick={() => void handleJoin()}
                  disabled={isJoining}
                  icon="worlds"
                >
                  {isJoining ? "Joining..." : "Join Campaign"}
                </Button>
                <Button
                  variant="secondary"
                  onClick={() => navigate("/worlds")}
                  disabled={isJoining}
                >
                  Not interested
                </Button>
              </div>
            </Card>
          )}
        </main>
      </Container>
      {/* Outside `MainLayout` like the play field, but unlike the play field
          it is an ordinary page with room for a footer. */}
      <AppFooter />
    </>
  );
}
