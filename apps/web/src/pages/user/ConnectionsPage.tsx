import { Suspense, useEffect } from "react";
import { Link, useLocation } from "react-router-dom";
import { SEO } from "@/components/seo/SEO";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { useFeatureFlags } from "@/hooks/useFeatureFlag";
import type { SeoConfig } from "@/types/seo";
import { CONNECTION_KINDS, kindForAnchor } from "./connections/kinds";
import type { ConnectionKind } from "./connections/kinds";

export const connectionsPageSeo: SeoConfig = {
  title: "Connections",
  description:
    "Everything outside ThunderForge connected to your account: assistants and local AI suites.",
  canonicalPath: "/settings/connections",
  noindex: true,
};

/**
 * Spec 114: one page for everything outside ThunderForge a person has
 * connected to their account, a section per kind of connection.
 *
 * Which sections show, and in what order, comes from `CONNECTION_KINDS`
 * alone, filtered by each kind's feature flag (FR-005, FR-014). Each section
 * loads its own code and data only when shown (FR-017), and fails on its own
 * (FR-012). An address fragment names a section: the page scrolls it into
 * view and moves focus to its heading (FR-006), or says the kind is switched
 * off here (FR-013).
 */
export function ConnectionsPage() {
  const { flags, known } = useFeatureFlags();
  const { hash } = useLocation();
  const shown = CONNECTION_KINDS.filter((kind) => flags[kind.flag] === true);
  const target = kindForAnchor(hash);
  const targetHidden =
    known && target !== null && !shown.some((k) => k.anchor === target.anchor);
  const targetShown = known && target !== null && !targetHidden;

  // On arrival and whenever the fragment changes. The section's frame (and
  // its heading) render with the page, before the lazy body loads, so the
  // heading is there to focus as soon as the flags are known.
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
          className="grid min-w-0 gap-6 py-8"
          data-testid="connections-page"
        >
          <header className="grid gap-1">
            <h1 className="text-2xl font-semibold">Connections</h1>
            <p className="text-sm text-muted-foreground">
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

          {!known ? (
            <p className="text-muted-foreground">Loading…</p>
          ) : shown.length === 0 ? (
            <p
              className="text-muted-foreground"
              data-testid="connections-none-offered"
            >
              This instance offers no outside connections at the moment.
            </p>
          ) : (
            <>
              <nav aria-label="Connections" data-testid="connections-nav">
                <ul className="flex flex-wrap gap-2">
                  {shown.map((kind) => (
                    <li key={kind.anchor}>
                      <Link
                        to={{ hash: kind.anchor }}
                        className="inline-flex min-h-11 items-center rounded-md px-3 text-sm underline-offset-4 hover:bg-muted hover:underline"
                      >
                        {kind.title}
                      </Link>
                    </li>
                  ))}
                </ul>
              </nav>
              {shown.map((kind) => (
                <ConnectionSection key={kind.anchor} kind={kind} />
              ))}
            </>
          )}
        </main>
      </Container>
    </>
  );
}

/** One kind's section: its heading, description and lazy body. */
function ConnectionSection({ kind }: { kind: ConnectionKind }) {
  const { Section } = kind;
  return (
    <section
      id={kind.anchor}
      aria-labelledby={`${kind.anchor}-heading`}
      data-testid={`connections-section-${kind.anchor}`}
      className="grid min-w-0 scroll-mt-[calc(var(--app-header-h,5rem)+1rem)] gap-4"
    >
      <header className="grid gap-1">
        <h2
          id={`${kind.anchor}-heading`}
          tabIndex={-1}
          className="text-xl font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {kind.title}
        </h2>
        <p className="text-sm text-muted-foreground">{kind.description}</p>
      </header>
      <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
        <Section />
      </Suspense>
    </section>
  );
}

export default ConnectionsPage;
