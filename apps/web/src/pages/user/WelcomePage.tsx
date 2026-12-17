import { useEffect, useState, type FormEvent } from "react";
import { Link, Navigate, useNavigate } from "react-router-dom";
import { getMyWorldsWithRole } from "@/api/world";
import { SEO } from "@/components/seo/SEO";
import { Badge } from "@thunderforge/ui/badge.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useAuth } from "@/hooks/useAuth";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { FEATURE_IMAGE_GENERATION } from "@/api/featureFlags";
import type { SeoConfig } from "@/types/seo";
import {
  isWorldMemberRole,
  roleLabel,
  runsTheWorld,
  type MyWorldEntry,
} from "@/types/world";

/** Whether the caller runs this table. A role string this build does not
 * recognise runs nothing. */
function runsThisTable(role: string): boolean {
  return isWorldMemberRole(role) && runsTheWorld(role);
}

/** Collapses the raw world_members role into this page's badges — Owner and
 * GM both run the table, so both read as "Game Master" here (the DM =
 * Owner-or-GM convention from spec 010). A Trusted Player is named as one:
 * the badge says what somebody is at that table, and ADR-099 made that a
 * thing worth knowing before walking in. */
function roleBadgeLabel(role: string): string {
  if (runsThisTable(role)) return "Game Master";
  return isWorldMemberRole(role) ? roleLabel(role) : "Player";
}

export const welcomePageSeo: SeoConfig = {
  title: "Welcome",
  description:
    "Return to ThunderForge and choose your next action: enter a world, create one, or join by invite code.",
  canonicalPath: "/welcome",
  noindex: true,
};

/** T001 (Foundational): fetches the user's world list once on mount — both
 * the zero-world redirect (T006, US1) and the hub's per-world shortcut
 * cards (T021, US3) read from this same fetch, per research.md §2. */
function useMyWorlds() {
  const [worlds, setWorlds] = useState<MyWorldEntry[] | null>(null);
  const [error, setError] = useState<Error | null>(null);

  useEffect(() => {
    let active = true;
    getMyWorldsWithRole()
      .then((result) => {
        if (active) {
          setWorlds(result);
        }
      })
      .catch((err) => {
        if (active) {
          setError(err instanceof Error ? err : new Error(String(err)));
        }
      });
    return () => {
      active = false;
    };
  }, []);

  return { worlds, error };
}

/** GM-run worlds first (the ones a returning user most likely needs to
 * get into quickly to prep/run a session), then worlds they play in —
 * rather than whatever order the backend's owned-then-member combine
 * happens to return. Stable otherwise (no secondary sort key). */
function sortWorldsByRole(entries: MyWorldEntry[]): MyWorldEntry[] {
  const rank = (role: string) => (runsThisTable(role) ? 0 : 1);
  return [...entries].sort((a, b) => rank(a.role) - rank(b.role));
}

export default function WelcomePage() {
  const { user } = useAuth();
  const navigate = useNavigate();
  const { worlds, error } = useMyWorlds();
  // Spec 112 US6: the Local AI suite card is there only while the instance
  // offers image generation.
  const imageGeneration = useFeatureFlag(FEATURE_IMAGE_GENERATION);
  const [inviteCode, setInviteCode] = useState("");
  const sortedWorlds = worlds ? sortWorldsByRole(worlds) : [];

  const handleJoinByCode = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = inviteCode.trim();
    if (trimmed) {
      navigate(`/join/${encodeURIComponent(trimmed)}`);
    }
  };

  // T006 (US1)/T010 (US3): a user with zero worlds never sees hub content —
  // straight to the create-world form, no extra click (FR-001). A user
  // whose worlds all failed to load is treated the same as zero for safety
  // rather than risking a stuck loading state.
  if (worlds !== null && worlds.length === 0) {
    return <Navigate to="/worlds/create" replace />;
  }

  if (worlds === null && !error) {
    return <Loader fullScreen label="Loading your worlds" />;
  }

  return (
    <>
      <SEO {...welcomePageSeo} />
      <Container>
        <main className="grid gap-8 py-8">
          <section className="grid gap-3">
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Welcome
            </p>
            <h1 className="text-3xl font-semibold">
              Welcome back to ThunderForge.
            </h1>
            <p className="max-w-2xl text-muted-foreground">
              {user?.username ?? "Welcome"}, your next step begins here.
            </p>
          </section>

          {/* T021 (US3): direct, one-click shortcuts into the user's actual
           * worlds — FR-009 — always shown once we know worlds.length > 0
           * (the zero case already redirected away above), regardless of
           * count (FR-001a: never auto-enter, even for exactly one). GM-run
           * worlds sort first (sortWorldsByRole) so a returning GM finds
           * their own tables without hunting past worlds they just play in. */}
          <section className="grid gap-4">
            <h2 className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Your worlds
            </h2>
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
              {sortedWorlds.map(({ world, role }) => (
                <Card
                  key={world.id}
                  surface="parchment"
                  className="grid gap-3 p-6"
                >
                  <div className="flex items-start justify-between gap-2">
                    <h3 className="text-lg font-semibold">{world.name}</h3>
                    <Badge
                      variant={runsThisTable(role) ? "default" : "secondary"}
                    >
                      {roleBadgeLabel(role)}
                    </Badge>
                  </div>
                  <p className="text-muted-foreground">
                    {world.description ?? "Jump back into this world."}
                  </p>
                  <Button asChild icon="worlds">
                    <Link to={`/world/${world.id}`}>Enter {world.name}</Link>
                  </Button>
                </Card>
              ))}
            </div>
          </section>

          <section className="grid gap-4">
            <h2 className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Get started
            </h2>
            <div className="grid gap-4 sm:grid-cols-2">
              <Card surface="leather" className="grid gap-3 p-6">
                <h3 className="text-lg font-semibold">Create a world</h3>
                <p className="text-muted-foreground">
                  Start a fresh tabletop chapter.
                </p>
                <Button asChild variant="secondary" icon="quill">
                  <Link to="/worlds/create">Create a World</Link>
                </Button>
              </Card>

              {/* T016 (US2): real invite-code entry — FR-007 — replaces the
               * dead CTA that used to link to /counter. */}
              <Card surface="stone" className="grid gap-3 p-6">
                <h3 className="text-lg font-semibold">Join via invite code</h3>
                <form onSubmit={handleJoinByCode} className="grid gap-3">
                  <Field label="Invite code" htmlFor="welcome-invite-code">
                    <Input
                      id="welcome-invite-code"
                      value={inviteCode}
                      onChange={(event) => setInviteCode(event.target.value)}
                      placeholder="Enter your code"
                    />
                  </Field>
                  <Button type="submit" variant="ghost" icon="spark">
                    Join via Invite Code
                  </Button>
                </form>
              </Card>
            </div>
          </section>

          {/*
            Spec 041 US1 (FR-001): the entrance to account settings. Enrolment
            has to be *reachable*, and the app has no account menu — the other
            per-user settings page (/settings/storage) is likewise only linked
            from the widgets that concern it. This is where a signed-in person
            already lands, so this is where the door goes.
          */}
          <section className="grid gap-4">
            <h2 className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Your account
            </h2>
            <div className="grid gap-4 sm:grid-cols-2">
              <Card surface="stone" className="grid gap-3 p-6">
                <h3 className="text-lg font-semibold">Account security</h3>
                <p className="text-muted-foreground">
                  Add a second factor, so a password on its own is not enough to
                  sign in as you.
                </p>
                <Button asChild variant="secondary" icon="shield">
                  <Link to="/settings/security">Account security</Link>
                </Button>
              </Card>
              <Card surface="stone" className="grid gap-3 p-6">
                <h3 className="text-lg font-semibold">Account standing</h3>
                <p className="text-muted-foreground">
                  Any takedowns against things you have shared, and what they
                  mean for sharing.
                </p>
                <Button asChild variant="secondary">
                  <Link to="/settings/standing">Account standing</Link>
                </Button>
              </Card>
              <Card surface="stone" className="grid gap-3 p-6">
                <h3 className="text-lg font-semibold">Connected assistants</h3>
                <p className="text-muted-foreground">
                  The AI assistants you have let reach your worlds, what they
                  did, and a way to disconnect each.
                </p>
                <Button asChild variant="secondary">
                  <Link to="/settings/assistants">Connected assistants</Link>
                </Button>
              </Card>
              {imageGeneration ? (
                <Card surface="stone" className="grid gap-3 p-6">
                  <h3 className="text-lg font-semibold">Local AI suite</h3>
                  <p className="text-muted-foreground">
                    Make pictures for your characters, lore and scenes on your
                    own graphics card.
                  </p>
                  <Button asChild variant="secondary">
                    <Link
                      to="/settings/local-ai"
                      data-testid="welcome-local-ai"
                    >
                      Local AI suite
                    </Link>
                  </Button>
                </Card>
              ) : null}
              <Card surface="stone" className="grid gap-3 p-6">
                <h3 className="text-lg font-semibold">Your data</h3>
                <p className="text-muted-foreground">
                  Download everything this account holds, or delete the account.
                </p>
                <Button asChild variant="secondary">
                  <Link to="/settings/account">Your account</Link>
                </Button>
              </Card>
            </div>
          </section>
        </main>
      </Container>
    </>
  );
}
