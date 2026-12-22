import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import { Link, useLocation } from "react-router-dom";
import { SEO } from "@/components/seo/SEO";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useFeatureFlags } from "@/hooks/useFeatureFlag";
import { FEATURE_CONNECTION_SHARING } from "@/api/featureFlags";
import type { SeoConfig } from "@/types/seo";
import {
  CONNECTION_GROUPS,
  CONNECTION_KINDS,
  kindForAnchor,
} from "./connections/kinds";
import { shownGroups, type ShownGroup } from "./connections/shown";
import {
  ConnectionCard,
  ConnectionStateBadge,
} from "./connections/ConnectionCard";
import type { ConnectionStatus } from "./connections/useReportConnection";

export const connectionsPageSeo: SeoConfig = {
  title: "Connections",
  description:
    "Everything outside ThunderForge connected to your account: assistants, your local AI suite and accounts at other services.",
  canonicalPath: "/settings/connections",
  noindex: true,
};

/** Spec 125 US2: requests waiting for the person's decision, while any. */
const WaitingForYouSection = lazy(
  retryImport(() => import("./connections/WaitingForYouSection")),
);

type Statuses = Readonly<Record<string, ConnectionStatus | null>>;

/**
 * Specs 114 and 118 (US9): one page for everything outside ThunderForge a
 * person has connected to their account.
 *
 * What shows comes from the registry alone (`CONNECTION_KINDS`, grouped by
 * `CONNECTION_GROUPS`), filtered by each kind's flag (FR-005, FR-130 to
 * FR-133). Each kind's panel loads its own code and data only when shown
 * (FR-017), fails on its own (FR-012), and reports its status and one
 * primary action (FR-134, FR-135). On a wide screen an overview of every
 * kind's status stands beside the kinds; on a narrow one, above them. An
 * address fragment names a kind: the page scrolls it into view and moves
 * focus to its heading (FR-006), or says the kind is switched off here
 * (FR-013).
 */
export function ConnectionsPage() {
  const { flags, known } = useFeatureFlags();
  const { hash } = useLocation();
  const groups = useMemo(
    () => shownGroups(CONNECTION_KINDS, CONNECTION_GROUPS, flags),
    [flags],
  );
  const shown = groups.flatMap((g) => g.kinds);
  const target = kindForAnchor(hash);
  const targetHidden =
    known && target !== null && !shown.some((k) => k.anchor === target.anchor);
  const targetShown = known && target !== null && !targetHidden;

  const [statuses, setStatuses] = useState<Statuses>({});
  const onReport = useCallback(
    (anchor: string, status: ConnectionStatus | null) =>
      setStatuses((now) =>
        now[anchor] === status ? now : { ...now, [anchor]: status },
      ),
    [],
  );

  // On arrival and whenever the fragment changes. The kind's heading renders
  // with the page, before its lazy panel loads, so it is there to focus as
  // soon as the flags are known.
  useEffect(() => {
    if (!targetShown || target === null) return;
    const heading = document.getElementById(`${target.anchor}-heading`);
    if (!heading) return;
    heading.focus({ preventScroll: true });
    document.getElementById(target.anchor)?.scrollIntoView({ block: "start" });
  }, [targetShown, target]);

  return (
    <>
      <SEO {...connectionsPageSeo} />
      <Container>
        <main
          className="grid min-w-0 gap-8 py-8"
          data-testid="connections-page"
        >
          <header className="grid gap-2">
            <h1 className="text-2xl font-semibold text-balance sm:text-3xl">
              Connections
            </h1>
            <p className="max-w-[62ch] text-muted-foreground">
              Everything outside ThunderForge that you have connected to your
              account. Disconnecting one stops it at once.
            </p>
          </header>

          {targetHidden && target ? (
            <p
              role="status"
              className="text-sm text-muted-foreground"
              data-testid="connections-kind-off"
            >
              {target.title} is switched off on this instance.
            </p>
          ) : null}

          {flags[FEATURE_CONNECTION_SHARING] === true ? (
            <Suspense fallback={null}>
              <WaitingForYouSection />
            </Suspense>
          ) : null}

          {!known ? (
            <Loader label="Loading connections" />
          ) : groups.length === 0 ? (
            <p
              className="text-muted-foreground"
              data-testid="connections-none-offered"
            >
              This instance offers no outside connections at the moment.
            </p>
          ) : (
            <div className="grid min-w-0 gap-8 lg:grid-cols-[17rem_minmax(0,1fr)] lg:items-start lg:gap-10">
              <Overview groups={groups} statuses={statuses} />
              <div className="grid min-w-0 gap-12">
                {groups.map(({ group, kinds }) => (
                  <section
                    key={group.id}
                    aria-labelledby={`connections-group-${group.id}`}
                    data-testid={`connections-group-${group.id}`}
                    className="grid min-w-0 gap-6"
                  >
                    <header className="grid gap-1">
                      <h2
                        id={`connections-group-${group.id}`}
                        className="text-xl font-semibold text-balance"
                      >
                        {group.label}
                      </h2>
                      <p className="max-w-[62ch] text-sm text-muted-foreground">
                        {group.description}
                      </p>
                    </header>
                    <div className="grid min-w-0 gap-8">
                      {kinds.map((kind) => (
                        <ConnectionCard
                          key={kind.anchor}
                          kind={kind}
                          status={statuses[kind.anchor]}
                          onReport={onReport}
                          sharingOn={flags[FEATURE_CONNECTION_SHARING] === true}
                        />
                      ))}
                    </div>
                  </section>
                ))}
              </div>
            </div>
          )}
        </main>
      </Container>
    </>
  );
}

/**
 * Every shown kind's status at a glance, grouped as the page is; each entry
 * leads to its kind. Beside the kinds on a wide screen, above them on a
 * narrow one.
 */
function Overview({
  groups,
  statuses,
}: {
  groups: readonly ShownGroup[];
  statuses: Statuses;
}) {
  return (
    <nav
      aria-label="Connections"
      data-testid="connections-nav"
      className="min-w-0 lg:sticky lg:top-[calc(var(--app-header-h,5rem)+1rem)]"
    >
      <Card surface="parchment" className="grid min-w-0 gap-4 p-4">
        {groups.map(({ group, kinds }) => (
          <div key={group.id} className="grid gap-1">
            <p className="text-sm font-semibold text-muted-foreground">
              {group.label}
            </p>
            <ul className="grid">
              {kinds.map((kind) => (
                <li key={kind.anchor}>
                  <Link
                    to={{ hash: kind.anchor }}
                    data-testid={`connections-nav-${kind.anchor}`}
                    className="-mx-2 flex min-h-11 min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 rounded-md px-2 py-1 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                  >
                    <span className="min-w-0 font-medium">{kind.title}</span>
                    <ConnectionStateBadge
                      status={statuses[kind.anchor]}
                      testId={`connections-nav-status-${kind.anchor}`}
                    />
                  </Link>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </Card>
    </nav>
  );
}

export default ConnectionsPage;
