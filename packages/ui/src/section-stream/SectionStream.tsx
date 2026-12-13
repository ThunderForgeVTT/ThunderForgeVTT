import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Link, useLocation, useNavigate } from "react-router-dom";
import { Button } from "../button/Button";
import { FantasyIcon, type FantasyIconName } from "../fantasy-icon/FantasyIcon";
import { LazyBoundary } from "../lazy-boundary/LazyBoundary";
import { Loader } from "../loader/Loader";
import { cn } from "../utils";
import {
  activeSectionIndex,
  sectionForLocation,
  type SectionAddress,
} from "./sectionStream";

export interface StreamSection extends SectionAddress {
  /** The nav entry's words. */
  label: string;
  icon: FantasyIconName;
  /** The section's heading, when it should say more than the label. */
  title?: string;
  description?: ReactNode;
  /** `data-testid` of the nav entry. */
  navTestId: string;
  /** Which nav group the entry sits in; groups other than the first are set
   * apart under their own label. */
  group?: string;
  /** What the section shows. Called only once the section is near the
   * screen, so it can return a `React.lazy` component and the code for a
   * section nobody scrolls to never downloads. */
  render: () => ReactNode;
}

export interface StreamNavGroup {
  key: string;
  label?: string;
  testId?: string;
}

export interface SectionStreamProps {
  sections: readonly StreamSection[];
  /** The page's own heading and anything that stands above every section. */
  header: ReactNode;
  navLabel: string;
  navTestId: string;
  toggleTestId: string;
  /** `localStorage` key remembering a collapsed rail. */
  collapseStorageKey: string;
  groups?: readonly StreamNavGroup[];
}

/** How far ahead of the screen a section starts loading. */
const LOAD_AHEAD = "150% 0px 150% 0px";

/** The reading line sits this far below the section's scroll margin. */
const READING_LINE_SLACK = 96;

function readStoredCollapsed(key: string): boolean {
  try {
    return window.localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

const sectionDomId = (id: string) => `section-${id}`;
const headingDomId = (id: string) => `section-${id}-heading`;

/**
 * One long page of sections, each of which keeps its own URL (the admin
 * portal, a world's pages).
 *
 * # What it replaces, and why the last attempt failed
 *
 * These pages were one route per section. Spec 031's playtest saw an earlier
 * stacked version and reported that the navigation did nothing: every link
 * led to the same screen and nothing on it said it had moved. So here the
 * nav does three visible things on every click: the page scrolls to the
 * section, the entry lights up, and the address changes. Scrolling by hand
 * does the last two as well.
 *
 * # URLs
 *
 * Every section keeps the URL it had as a page. Arriving at one scrolls to
 * it; scrolling past one rewrites the address to it with a `replace`, so
 * history is not flooded. A nav click is an ordinary `Link`, a `push`, so
 * Back returns to where the reader was.
 *
 * # Loading
 *
 * A section's body is rendered only once it comes within one and a half
 * screens of view, or is jumped to, and then stays. Until then a placeholder
 * holds its place. While a jump is scrolling, nothing new is loaded, so the
 * sections it passes cannot grow under it and move the place it is heading
 * for. Content loading above the reader afterwards is held still by the
 * browser's scroll anchoring.
 *
 * # Small screens
 *
 * The rail becomes a strip that sticks under the app header and scrolls
 * sideways, keeping the current entry in view.
 */
export function SectionStream({
  sections,
  header,
  navLabel,
  navTestId,
  toggleTestId,
  collapseStorageKey,
  groups = [{ key: "main" }],
}: SectionStreamProps) {
  const location = useLocation();
  const navigate = useNavigate();
  const [collapsed, setCollapsed] = useState(() =>
    readStoredCollapsed(collapseStorageKey),
  );
  const [mounted, setMounted] = useState<ReadonlySet<string>>(new Set());
  const [activeId, setActiveId] = useState<string>(
    () =>
      sectionForLocation(sections, location.pathname, location.search)?.id ??
      sections[0]?.id ??
      "",
  );
  const activeRef = useRef(activeId);
  const jumpingRef = useRef(false);
  // What a jump landed on, held in place while what is around it loads, until
  // the reader scrolls for themselves.
  const pinnedRef = useRef<(() => HTMLElement | null) | null>(null);
  const streamRef = useRef<HTMLDivElement>(null);
  const firstJumpRef = useRef(true);
  const stripRef = useRef<HTMLDivElement>(null);
  const sectionsRef = useRef(sections);
  // Kept current before the effects below read it; declared first so it
  // runs first.
  useLayoutEffect(() => {
    sectionsRef.current = sections;
  }, [sections]);

  useEffect(() => {
    try {
      window.localStorage.setItem(collapseStorageKey, collapsed ? "1" : "0");
    } catch {
      // Blocked storage only means the rail forgets between visits.
    }
  }, [collapsed, collapseStorageKey]);

  const mount = useCallback((id: string) => {
    setMounted((current) => {
      if (current.has(id)) return current;
      const next = new Set(current);
      next.add(id);
      return next;
    });
  }, []);

  const markActive = useCallback((id: string) => {
    activeRef.current = id;
    setActiveId(id);
  }, []);

  /**
   * Scroll to a section, loading it first. After the scroll settles, checks
   * where it landed and corrects once, and scrolls on to an anchor inside
   * the section if the URL names one.
   */
  const jumpTo = useCallback(
    (id: string, behavior: ScrollBehavior, hash?: string) => {
      mount(id);
      markActive(id);
      jumpingRef.current = true;
      pinnedRef.current = null;
      const element = document.getElementById(sectionDomId(id));
      if (!element) {
        jumpingRef.current = false;
        return;
      }
      const settle = () => {
        window.removeEventListener("scrollend", settle);
        window.removeEventListener("scroll", moving);
        window.clearTimeout(fallback);
        jumpingRef.current = false;
        pinnedRef.current = () => element;
        realign(element);
        if (hash) {
          pinAnchorWhenItAppears(hash.slice(1), pinnedRef);
        }
      };
      // `scrollend` does not fire when nothing had to move, so a quiet
      // spell settles too, but only before anything has moved. Once the
      // scroll is under way it ends at `scrollend`: a smooth scroll can stall
      // for longer than a quiet spell (spec 104 caught one pausing 300ms on a
      // loaded machine), and settling then corrected the landing mid-flight,
      // after which the scroll carried on past the section. The long quiet
      // spell is only a backstop for a `scrollend` that never comes.
      let fallback = window.setTimeout(settle, 300);
      const moving = () => {
        window.clearTimeout(fallback);
        fallback = window.setTimeout(settle, 2000);
      };
      window.addEventListener("scrollend", settle);
      window.addEventListener("scroll", moving, { passive: true });
      element.scrollIntoView({ block: "start", behavior });
    },
    [mount, markActive],
  );

  // Arriving, Back and Forward, and links from elsewhere into the stream.
  // The stream's own rewrites name the section already active, so they fall
  // through here without moving anything.
  useLayoutEffect(() => {
    const target = sectionForLocation(
      sectionsRef.current,
      location.pathname,
      location.search,
    );
    if (!target) return;
    const first = firstJumpRef.current;
    firstJumpRef.current = false;
    if (first) {
      mount(target.id);
      if (target.id !== sectionsRef.current[0]?.id || location.hash) {
        jumpTo(target.id, "instant", location.hash || undefined);
      } else {
        // Landing on the first section starts at the top, page heading and
        // all. The router keeps the window's scroll across navigations, so
        // a page left far down would otherwise open this one far down too,
        // and the address would follow it there.
        window.scrollTo({ top: 0, behavior: "instant" });
      }
      return;
    }
    if (target.id !== activeRef.current) {
      jumpTo(target.id, "smooth", location.hash || undefined);
    }
  }, [location.pathname, location.search, location.hash, jumpTo, mount]);

  // Hold a jump's target in place while sections load around it. Scroll
  // anchoring would do this if it always chose the right anchor; it does
  // not, and a page that drifts off the section it was sent to rewrites its
  // own address to the wrong one.
  useEffect(() => {
    const stream = streamRef.current;
    if (!stream || typeof ResizeObserver === "undefined") return;
    const hold = () => {
      const element = pinnedRef.current?.();
      if (element && !jumpingRef.current) realign(element);
    };
    const observer = new ResizeObserver(hold);
    observer.observe(stream);
    // Whatever moved the page, the reader did not (they would have ended the
    // hold first): put the landing back once the page is at rest. A scroll
    // still running when the jump settled ends here.
    window.addEventListener("scrollend", hold);
    const release = () => {
      pinnedRef.current = null;
    };
    // Any key: Tab moves focus, and the page with it, as surely as the
    // arrow keys scroll it.
    window.addEventListener("wheel", release, { passive: true });
    window.addEventListener("touchstart", release, { passive: true });
    window.addEventListener("pointerdown", release);
    window.addEventListener("keydown", release);
    return () => {
      observer.disconnect();
      window.removeEventListener("scrollend", hold);
      window.removeEventListener("wheel", release);
      window.removeEventListener("touchstart", release);
      window.removeEventListener("pointerdown", release);
      window.removeEventListener("keydown", release);
    };
  }, []);

  // Load sections as they come near.
  useEffect(() => {
    const observer = new IntersectionObserver(
      (entries) => {
        if (jumpingRef.current) return;
        for (const entry of entries) {
          if (entry.isIntersecting) {
            mount(entry.target.getAttribute("data-section-id") ?? "");
          }
        }
      },
      { rootMargin: LOAD_AHEAD },
    );
    for (const section of sections) {
      const element = document.getElementById(sectionDomId(section.id));
      if (element) observer.observe(element);
    }
    // A jump suspends loading; when it ends, the observer has to be asked
    // again, because it only reports changes.
    const reobserve = () => {
      if (jumpingRef.current) return;
      for (const section of sectionsRef.current) {
        const element = document.getElementById(sectionDomId(section.id));
        if (element) {
          observer.unobserve(element);
          observer.observe(element);
        }
      }
    };
    window.addEventListener("scrollend", reobserve);
    return () => {
      observer.disconnect();
      window.removeEventListener("scrollend", reobserve);
    };
  }, [sections, mount]);

  // Follow the reader, and keep the address on the section they are in.
  useEffect(() => {
    let frame = 0;
    const update = () => {
      frame = 0;
      if (jumpingRef.current || pinnedRef.current) return;
      const list = sectionsRef.current;
      const elements = list.map((section) =>
        document.getElementById(sectionDomId(section.id)),
      );
      if (elements.some((element) => element === null) || !elements[0]) {
        return;
      }
      const margin = parseFloat(getComputedStyle(elements[0]).scrollMarginTop);
      const index = activeSectionIndex(
        elements.map((element) => element!.getBoundingClientRect().top),
        margin + READING_LINE_SLACK,
      );
      const next = list[index];
      // Only while the address is still one of ours: a navigation away runs
      // as a transition, which keeps this page mounted (and scrolling) while
      // the next page loads, and a rewrite then would cancel it.
      const here = sectionForLocation(
        list,
        window.location.pathname,
        window.location.search,
      );
      if (next && here && next.id !== activeRef.current) {
        markActive(next.id);
        navigate(next.href, { replace: true, preventScrollReset: true });
      }
    };
    const onScroll = () => {
      if (frame === 0) frame = window.requestAnimationFrame(update);
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      window.removeEventListener("scroll", onScroll);
      if (frame !== 0) window.cancelAnimationFrame(frame);
    };
  }, [navigate, markActive]);

  // On a phone, keep the current entry visible in the strip. Scrolls the
  // strip alone: `scrollIntoView` would scroll the page as well.
  useEffect(() => {
    const strip = stripRef.current;
    if (!strip || strip.scrollWidth <= strip.clientWidth) return;
    const entry = strip.querySelector<HTMLElement>(
      `[data-section-link="${activeId}"]`,
    );
    if (!entry) return;
    const left = entry.offsetLeft - (strip.clientWidth - entry.offsetWidth) / 2;
    strip.scrollTo({ left, behavior: "smooth" });
  }, [activeId]);

  const renderLink = (section: StreamSection) => {
    const active = section.id === activeId;
    return (
      <Link
        key={section.id}
        to={section.href}
        data-testid={section.navTestId}
        data-section-link={section.id}
        title={collapsed ? section.label : undefined}
        aria-current={active ? "page" : undefined}
        onClick={(event) => {
          if (
            event.metaKey ||
            event.ctrlKey ||
            event.shiftKey ||
            event.button !== 0
          ) {
            return;
          }
          jumpTo(section.id, "smooth");
          // Reading on from the nav starts in the section: focus moves to
          // its heading, so the next Tab is the section's first control.
          document
            .getElementById(headingDomId(section.id))
            ?.focus({ preventScroll: true });
        }}
        className={cn(
          "flex shrink-0 items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors lg:shrink",
          collapsed && "lg:justify-center lg:px-2",
          active
            ? "bg-primary/10 text-primary"
            : "text-muted-foreground hover:bg-secondary hover:text-foreground",
        )}
      >
        <FantasyIcon name={section.icon} size={18} />
        {/* Collapsing hides labels in the rail only; the phone strip keeps
            them, where an icon alone would be the whole navigation. */}
        <span
          className={cn(
            "whitespace-nowrap lg:whitespace-normal",
            collapsed && "lg:hidden",
          )}
        >
          {section.label}
        </span>
      </Link>
    );
  };

  const groupKey = (section: StreamSection) =>
    section.group ?? groups[0]?.key ?? "main";

  return (
    // `minmax(0, 1fr)` columns throughout rather than the implicit `auto`:
    // an auto track is as wide as its widest child's content, so one wide
    // table held the whole page wider than a phone.
    <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-6">
      {header}
      <div className="flex flex-col items-stretch gap-6 lg:flex-row lg:items-start">
        <nav
          aria-label={navLabel}
          data-testid={navTestId}
          className={cn(
            // Phone: a strip pinned under the app header, edge to edge.
            "sticky top-[var(--app-header-h,5rem)] z-20 -mx-4 border-b border-border bg-background/95 px-4 py-2 backdrop-blur-sm sm:-mx-6 sm:px-6",
            // Desktop: a rail pinned beside the sections.
            "lg:top-[calc(var(--app-header-h,5rem)+1.5rem)] lg:mx-0 lg:grid lg:max-h-[calc(100dvh-var(--app-header-h,5rem)-3rem)] lg:shrink-0 lg:gap-4 lg:overflow-y-auto lg:rounded-xl lg:border lg:bg-card lg:p-3 lg:backdrop-blur-none lg:transition-[width]",
            collapsed ? "lg:w-[3.75rem]" : "lg:w-56",
          )}
        >
          {/* Collapsing makes room beside the sections, which only exists
              from `lg` up. */}
          <div
            className={cn(
              "hidden items-center lg:flex",
              collapsed ? "justify-center" : "justify-end",
            )}
          >
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon="arrow-left"
              iconPosition={collapsed ? "start" : "end"}
              className={collapsed ? "[&_svg]:rotate-180" : undefined}
              data-testid={toggleTestId}
              onClick={() => setCollapsed((current) => !current)}
              aria-label={
                collapsed ? "Expand navigation" : "Collapse navigation"
              }
            >
              {collapsed ? "" : "Collapse"}
            </Button>
          </div>
          <div
            ref={stripRef}
            className="flex gap-1 overflow-x-auto [scrollbar-width:none] lg:grid lg:gap-4 lg:overflow-visible"
          >
            {groups.map((group, index) => {
              const entries = sections.filter(
                (section) => groupKey(section) === group.key,
              );
              if (entries.length === 0) return null;
              return (
                <div
                  key={group.key}
                  data-testid={group.testId}
                  className={cn(
                    "flex gap-1 lg:grid",
                    index > 0 &&
                      "ml-1 border-l border-border pl-2 lg:ml-0 lg:border-t lg:border-l-0 lg:pt-3 lg:pl-0",
                  )}
                >
                  {group.label && !collapsed ? (
                    <p className="hidden px-3 pb-1 text-xs font-semibold text-muted-foreground lg:block">
                      {group.label}
                    </p>
                  ) : null}
                  {entries.map(renderLink)}
                </div>
              );
            })}
          </div>
        </nav>

        <div
          ref={streamRef}
          className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)] gap-14"
        >
          {sections.map((section, index) => (
            <StreamSectionBlock
              key={section.id}
              section={section}
              mounted={mounted.has(section.id)}
              last={index === sections.length - 1}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

function StreamSectionBlock({
  section,
  mounted,
  last,
}: {
  section: StreamSection;
  mounted: boolean;
  last: boolean;
}) {
  const headingId = headingDomId(section.id);
  return (
    <section
      id={sectionDomId(section.id)}
      data-section-id={section.id}
      data-testid={`stream-section-${section.id}`}
      aria-labelledby={headingId}
      className={cn(
        "grid min-w-0 grid-cols-[minmax(0,1fr)] content-start gap-4",
        // Below the pinned header, and below the strip on a phone.
        "scroll-mt-[calc(var(--app-header-h,5rem)+4.5rem)] lg:scroll-mt-[calc(var(--app-header-h,5rem)+1.5rem)]",
        // Room after the last section for its top to reach the reading
        // line, so the nav can light it up and land on it like any other.
        last && "min-h-[calc(100dvh-var(--app-header-h,5rem)-6rem)]",
      )}
    >
      <header className="flex items-start gap-3">
        <span
          aria-hidden="true"
          className="mt-0.5 grid size-9 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary"
        >
          <FantasyIcon name={section.icon} size={18} />
        </span>
        <div className="grid min-w-0 gap-1">
          <h2
            id={headingId}
            tabIndex={-1}
            className="rounded-sm text-xl font-semibold text-balance focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-ring"
          >
            {section.title ?? section.label}
          </h2>
          {section.description ? (
            <p className="max-w-[70ch] text-sm text-muted-foreground">
              {section.description}
            </p>
          ) : null}
        </div>
      </header>
      {mounted ? (
        <LazyBoundary
          what={section.label}
          fallback={<SectionPlaceholder label={section.label} />}
        >
          {section.render()}
        </LazyBoundary>
      ) : (
        <SectionPlaceholder label={section.label} />
      )}
    </section>
  );
}

function SectionPlaceholder({ label }: { label: string }) {
  return (
    <div
      aria-busy="true"
      className="grid min-h-64 place-items-center rounded-xl border border-dashed border-border/70"
    >
      <Loader label={`Loading ${label.toLowerCase()}`} />
    </div>
  );
}

/** Put an element back at the top, if something has moved it. */
function realign(element: HTMLElement) {
  const top = element.getBoundingClientRect().top;
  const margin = parseFloat(getComputedStyle(element).scrollMarginTop) || 0;
  if (Math.abs(top - margin) > 4) {
    element.scrollIntoView({ block: "start", behavior: "instant" });
  }
}

/**
 * Move the hold onto an element inside the section once it exists: the
 * section may still be fetching what the anchor names. Gives up after a few
 * seconds, or as soon as the reader takes over.
 */
function pinAnchorWhenItAppears(
  id: string,
  pinned: { current: (() => HTMLElement | null) | null },
) {
  const held = pinned.current;
  const deadline = Date.now() + 4000;
  const tryNow = () => {
    if (pinned.current !== held) return;
    const element = document.getElementById(id);
    if (element) {
      pinned.current = () => element;
      realign(element);
      return;
    }
    if (Date.now() < deadline) window.setTimeout(tryNow, 150);
  };
  tryNow();
}
