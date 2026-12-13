import {
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { useLocation, useNavigate, useNavigationType } from "react-router-dom";
import { FantasyIcon, type FantasyIconName } from "../fantasy-icon/FantasyIcon";
import { LazyBoundary } from "../lazy-boundary/LazyBoundary";
import { Loader } from "../loader/Loader";
import { SectionNav } from "../section-nav/SectionNav";
import { cn } from "../utils";
import {
  activeSectionIndex,
  sectionForLocation,
  type SectionAddress,
  historyKey,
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

/** What a page that draws its own navigation can ask of the stream. */
export interface SectionStreamHandle {
  /** Scroll to a section, loading it first, and move focus to its heading. */
  jumpTo: (id: string) => void;
}

interface StreamNavProps {
  navLabel: string;
  navTestId: string;
  toggleTestId: string;
  /** `localStorage` key remembering a collapsed rail. */
  collapseStorageKey: string;
  groups?: readonly StreamNavGroup[];
  externalNav?: false;
}

/**
 * Spec 105: a page whose navigation lives around it (a world's frame) draws
 * none of its own. It hears which section is in view, and jumps through the
 * handle.
 */
interface ExternalNavProps {
  externalNav: true;
  onActiveChange?: (id: string) => void;
  handleRef?: Ref<SectionStreamHandle>;
}

export type SectionStreamProps = {
  sections: readonly StreamSection[];
  /** The page's own heading and anything that stands above every section. */
  header?: ReactNode;
  /**
   * Spec 105 (FR-004): a `sessionStorage` prefix under which the stream
   * remembers where the reader was in each history entry, so coming Back to
   * the page returns to that place rather than to the top of the section.
   */
  rememberScroll?: string;
} & (StreamNavProps | ExternalNavProps);

/** Where the reader was: a section, and how far into it the window's top was. */
interface StreamPlace {
  id: string;
  offset: number;
}

/** How far ahead of the screen a section starts loading. */
const LOAD_AHEAD = "150% 0px 150% 0px";

/** The reading line sits this far below the section's scroll margin. */
const READING_LINE_SLACK = 96;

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
export function SectionStream(props: SectionStreamProps) {
  const { sections, header, rememberScroll } = props;
  const external = props.externalNav === true ? props : null;
  const own = props.externalNav === true ? null : props;
  const onActiveChange = external?.onActiveChange;
  const location = useLocation();
  const navigationType = useNavigationType();
  const navigate = useNavigate();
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
  // How far into the pinned element the window's top is held: 0 for a jump,
  // the remembered distance on the way Back.
  const pinOffsetRef = useRef(0);
  const streamRef = useRef<HTMLDivElement>(null);
  const firstJumpRef = useRef(true);
  const sectionsRef = useRef(sections);
  // Kept current before the effects below read it; declared first so it
  // runs first.
  useLayoutEffect(() => {
    sectionsRef.current = sections;
  }, [sections]);

  const mount = useCallback((id: string) => {
    setMounted((current) => {
      if (current.has(id)) return current;
      const next = new Set(current);
      next.add(id);
      return next;
    });
  }, []);

  const onActiveChangeRef = useRef(onActiveChange);
  useLayoutEffect(() => {
    onActiveChangeRef.current = onActiveChange;
  }, [onActiveChange]);

  const markActive = useCallback((id: string) => {
    activeRef.current = id;
    setActiveId(id);
    onActiveChangeRef.current?.(id);
  }, []);

  /**
   * Scroll to a section, loading it first. After the scroll settles, checks
   * where it landed and corrects once, and scrolls on to an anchor inside
   * the section if the URL names one.
   */
  const jumpTo = useCallback(
    (id: string, behavior: ScrollBehavior, hash?: string, offset = 0) => {
      mount(id);
      markActive(id);
      jumpingRef.current = true;
      pinnedRef.current = null;
      pinOffsetRef.current = offset;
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
        realign(element, offset);
        if (hash) {
          pinAnchorWhenItAppears(hash.slice(1), pinnedRef, pinOffsetRef);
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

  const jumpAndFocus = useCallback(
    (id: string) => {
      jumpTo(id, "smooth");
      // Reading on from the nav starts in the section: focus moves to its
      // heading, so the next Tab is the section's first control.
      document.getElementById(headingDomId(id))?.focus({ preventScroll: true });
    },
    [jumpTo],
  );

  useImperativeHandle(external?.handleRef, () => ({ jumpTo: jumpAndFocus }), [
    jumpAndFocus,
  ]);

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
      const place =
        navigationType === "POP" && rememberScroll
          ? readPlace(
              rememberScroll,
              historyKey(location.key, location.pathname + location.search),
            )
          : null;
      if (
        place &&
        sectionsRef.current.some((section) => section.id === place.id)
      ) {
        jumpTo(place.id, "instant", undefined, place.offset);
      } else if (target.id !== sectionsRef.current[0]?.id || location.hash) {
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
    // The rest of the location is read only on arrival, above.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [location.pathname, location.search, location.hash, jumpTo, mount]);

  // Remember where the reader is, for this history entry, once the page is at
  // rest. The stream's own rewrites replace the entry, so the key is read
  // when the scroll ends, not when the page opened.
  const locationKeyRef = useRef(location.key);
  useLayoutEffect(() => {
    locationKeyRef.current = location.key;
  }, [location.key]);
  useEffect(() => {
    if (!rememberScroll) return;
    let timer = 0;
    const save = () => {
      timer = 0;
      if (jumpingRef.current) return;
      const id = activeRef.current;
      const element = document.getElementById(sectionDomId(id));
      if (!element) return;
      const margin = parseFloat(getComputedStyle(element).scrollMarginTop) || 0;
      writePlace(
        rememberScroll,
        historyKey(
          locationKeyRef.current,
          window.location.pathname + window.location.search,
        ),
        {
          id,
          offset: margin - element.getBoundingClientRect().top,
        },
      );
    };
    const onScroll = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(save, 150);
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      window.removeEventListener("scroll", onScroll);
      window.clearTimeout(timer);
    };
  }, [rememberScroll]);

  // Hold a jump's target in place while sections load around it. Scroll
  // anchoring would do this if it always chose the right anchor; it does
  // not, and a page that drifts off the section it was sent to rewrites its
  // own address to the wrong one.
  useEffect(() => {
    const stream = streamRef.current;
    if (!stream || typeof ResizeObserver === "undefined") return;
    const hold = () => {
      const element = pinnedRef.current?.();
      if (element && !jumpingRef.current) {
        realign(element, pinOffsetRef.current);
      }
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

  return (
    // `minmax(0, 1fr)` columns throughout rather than the implicit `auto`:
    // an auto track is as wide as its widest child's content, so one wide
    // table held the whole page wider than a phone.
    <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-6">
      {header}
      <div className="flex flex-col items-stretch gap-6 lg:flex-row lg:items-start">
        {own ? (
          <SectionNav
            items={sections}
            groups={own.groups}
            activeId={activeId}
            onSelect={(id) => jumpAndFocus(id)}
            navLabel={own.navLabel}
            navTestId={own.navTestId}
            toggleTestId={own.toggleTestId}
            collapseStorageKey={own.collapseStorageKey}
          />
        ) : null}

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

/**
 * Put an element back where it was held, if something has moved it: its top
 * at its scroll margin, or `offset` pixels above that.
 */
function realign(element: HTMLElement, offset = 0) {
  const top = element.getBoundingClientRect().top;
  const margin = parseFloat(getComputedStyle(element).scrollMarginTop) || 0;
  const drift = top - (margin - offset);
  if (Math.abs(drift) > 4) {
    window.scrollBy({ top: drift, behavior: "instant" });
  }
}

function placeKey(prefix: string, locationKey: string) {
  return `${prefix}:${locationKey}`;
}

function readPlace(prefix: string, locationKey: string): StreamPlace | null {
  try {
    const raw = window.sessionStorage.getItem(placeKey(prefix, locationKey));
    if (!raw) return null;
    const place = JSON.parse(raw) as Partial<StreamPlace>;
    return typeof place.id === "string" && typeof place.offset === "number"
      ? { id: place.id, offset: place.offset }
      : null;
  } catch {
    return null;
  }
}

function writePlace(prefix: string, locationKey: string, place: StreamPlace) {
  try {
    window.sessionStorage.setItem(
      placeKey(prefix, locationKey),
      JSON.stringify(place),
    );
  } catch {
    // Blocked storage only means Back opens at the section's top.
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
  pinOffset: { current: number },
) {
  const held = pinned.current;
  const deadline = Date.now() + 4000;
  const tryNow = () => {
    if (pinned.current !== held) return;
    const element = document.getElementById(id);
    if (element) {
      pinned.current = () => element;
      pinOffset.current = 0;
      realign(element);
      return;
    }
    if (Date.now() < deadline) window.setTimeout(tryNow, 150);
  };
  tryNow();
}
