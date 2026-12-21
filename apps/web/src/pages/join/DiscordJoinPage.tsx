import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { SEO } from "@/components/seo/SEO";
import { AppFooter } from "@/components/navigation/AppFooter";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { GraphQLRequestError } from "@/api/graphqlClient";
import { DISCORD_LINK_START } from "@/api/discord";
import {
  GRANT_LABEL,
  afterJoining,
  fetchDiscordInvite,
  joinWithDiscordInvite,
  type DiscordInviteJoined,
  type DiscordInvitePreview,
} from "@/api/discordInvites";
import type { SeoConfig } from "@/types/seo";

export const discordJoinPageSeo: SeoConfig = {
  title: "Join through Discord",
  description: "Accept a Discord invite to a ThunderForge world.",
  canonicalPath: "/join/discord",
  noindex: true,
};

/** Why an invite admits no one, in the reader's words. */
const REFUSED: Record<string, string> = {
  used: "This invite has already been used. Ask your Game Master for a new one.",
  revoked: "Your Game Master withdrew this invite.",
  expired: "This invite has expired. Ask your Game Master for a new one.",
};

function refusalText(e: unknown): string {
  if (e instanceof GraphQLRequestError) {
    const code = e.codes?.[0];
    switch (code) {
      case "INVITE_USED":
        return REFUSED.used;
      case "INVITE_REVOKED":
        return REFUSED.revoked;
      case "INVITE_EXPIRED":
        return REFUSED.expired;
      case "INVITE_UNKNOWN":
        return "This invite link is not one ThunderForge knows. Check it was copied whole.";
      default:
        return e.errors[0] ?? e.message;
    }
  }
  return e instanceof Error ? e.message : String(e);
}

/**
 * Spec 123 US4 (FR-040 to FR-043): `/join/discord/:token`, where a Discord
 * invite's button leads. Signed in (the route sends a visitor to sign in
 * first, where the instance's own sign-up policy applies, FR-041a), the
 * person sees the world, who invited them and the offered character, and
 * joins with the invite's role. The invite is used only by that join.
 * Joined with another account than the Discord one invited, linking is
 * offered, not forced; then the claim screen, the offered character first.
 */
export default function DiscordJoinPage() {
  const navigate = useNavigate();
  const { token = "" } = useParams();
  const [preview, setPreview] = useState<DiscordInvitePreview | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [joining, setJoining] = useState(false);
  const [joined, setJoined] = useState<DiscordInviteJoined | null>(null);

  useEffect(() => {
    let live = true;
    fetchDiscordInvite(token)
      .then((found) => {
        if (!live) return;
        setPreview(found);
        setRefused(REFUSED[found.state] ?? null);
      })
      .catch((e: unknown) => live && setRefused(refusalText(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [token]);

  const join = async () => {
    setJoining(true);
    try {
      const done = await joinWithDiscordInvite(token);
      if (done.linkOffered) {
        setJoined(done);
      } else {
        navigate(afterJoining(done), { replace: true });
      }
    } catch (e) {
      setRefused(refusalText(e));
    } finally {
      setJoining(false);
    }
  };

  if (loading) {
    return <Loader fullScreen label="Loading the invite" />;
  }

  return (
    <>
      <SEO
        {...discordJoinPageSeo}
        title={
          preview
            ? `Join ${preview.worldName} | ThunderForge`
            : discordJoinPageSeo.title
        }
      />
      <Container>
        <main className="grid min-h-[60vh] place-items-center py-16">
          {joined ? (
            <Card
              surface="leather"
              className="grid w-full max-w-lg gap-4 p-6"
              data-testid="discord-join-link-offer"
            >
              <h1 className="text-2xl font-semibold">
                You joined {preview?.worldName ?? "the world"}
              </h1>
              <p className="text-muted-foreground">
                The invite was sent to a Discord account that is not linked to
                this ThunderForge account. Link it to roll from Discord as your
                character, or carry on without.
              </p>
              <div className="flex flex-wrap gap-3">
                <Button
                  data-testid="discord-join-continue"
                  onClick={() =>
                    navigate(afterJoining(joined), { replace: true })
                  }
                >
                  Choose your character
                </Button>
                <Button asChild variant="secondary">
                  <a href={DISCORD_LINK_START}>Link Discord</a>
                </Button>
              </div>
            </Card>
          ) : refused || !preview ? (
            <Card
              surface="stone"
              className="grid w-full max-w-lg gap-4 p-6 text-center"
              data-testid="discord-join-refused"
            >
              <h1 className="text-2xl font-semibold">
                This invite cannot be used
              </h1>
              <p className="text-muted-foreground">
                {refused ?? "This invite could not be opened."}
              </p>
              <Button onClick={() => navigate("/worlds")}>
                Return to my campaigns
              </Button>
            </Card>
          ) : preview.alreadyMember ? (
            <Card surface="leather" className="grid w-full max-w-lg gap-4 p-6">
              <h1 className="text-2xl font-semibold">{preview.worldName}</h1>
              <p className="text-muted-foreground">
                You&apos;re already in this world. The invite is left unused.
              </p>
              <Button onClick={() => navigate(`/world/${preview.worldId}`)}>
                Enter the world
              </Button>
            </Card>
          ) : (
            <Card
              surface="leather"
              className="grid w-full max-w-lg gap-4 p-6"
              data-testid="discord-join"
            >
              <div>
                <h1 className="text-2xl font-semibold">{preview.worldName}</h1>
                <p className="text-muted-foreground">
                  {preview.invitedBy
                    ? `${preview.invitedBy} invites you through Discord`
                    : "An invitation through Discord"}
                  , as {GRANT_LABEL[preview.role]}.
                </p>
              </div>
              {preview.offeredActorName ? (
                <p>
                  Offered to you: <strong>{preview.offeredActorName}</strong>
                </p>
              ) : null}
              <div className="flex flex-wrap gap-3">
                <Button
                  icon="worlds"
                  disabled={joining}
                  onClick={() => void join()}
                >
                  {joining ? "Joining..." : "Join"}
                </Button>
                <Button
                  variant="secondary"
                  disabled={joining}
                  onClick={() => navigate("/worlds")}
                >
                  Not now
                </Button>
              </div>
            </Card>
          )}
        </main>
      </Container>
      <AppFooter />
    </>
  );
}
