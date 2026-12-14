import { useEffect, useRef, useState, type MouseEvent } from "react";
import { Link } from "react-router-dom";
import { Button } from "../button/Button";
import { FantasyIcon, type FantasyIconName } from "../fantasy-icon/FantasyIcon";
import { cn } from "../utils";

export interface SectionNavItem {
  id: string;
  href: string;
  /** The entry's words. */
  label: string;
  icon: FantasyIconName;
  /** `data-testid` of the entry. */
  navTestId: string;
  /** Which group the entry sits in; groups other than the first are set
   * apart under their own label. */
  group?: string;
  /** The entry leads to a page of its own rather than a section of this
   * one; marked `data-section-destination` for whoever measures landings. */
  leavesPage?: boolean;
}

export interface SectionNavGroup {
  key: string;
  label?: string;
  testId?: string;
}

export interface SectionNavProps {
  items: readonly SectionNavItem[];
  groups?: readonly SectionNavGroup[];
  /** The entry to mark as the current one. */
  activeId: string | null;
  /**
   * A plain left click on an entry, before the link navigates. The stream
   * jumps to the section here; a destination needs nothing, since the link
   * goes there.
   */
  onSelect?: (id: string, event: MouseEvent<HTMLAnchorElement>) => void;
  navLabel: string;
  navTestId: string;
  toggleTestId: string;
  /** `localStorage` key remembering a collapsed rail. */
  collapseStorageKey: string;
}

function readStoredCollapsed(key: string): boolean {
  try {
    return window.localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

/**
 * The navigation beside a page of sections, or beside every page of a world
 * (spec 105): a rail pinned beside the content on a wide screen, collapsible
 * to its icons, and a strip pinned under the app header on a phone, which
 * scrolls sideways and keeps the current entry in view.
 *
 * Every entry is an ordinary link, so it can be opened in a new tab, and a
 * click pushes history, so Back returns to where the reader was.
 */
export function SectionNav({
  items,
  groups = [{ key: "main" }],
  activeId,
  onSelect,
  navLabel,
  navTestId,
  toggleTestId,
  collapseStorageKey,
}: SectionNavProps) {
  const [collapsed, setCollapsed] = useState(() =>
    readStoredCollapsed(collapseStorageKey),
  );
  const stripRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    try {
      window.localStorage.setItem(collapseStorageKey, collapsed ? "1" : "0");
    } catch {
      // Blocked storage only means the rail forgets between visits.
    }
  }, [collapsed, collapseStorageKey]);

  // On a phone, keep the current entry visible in the strip. Scrolls the
  // strip alone: `scrollIntoView` would scroll the page as well.
  useEffect(() => {
    const strip = stripRef.current;
    if (!strip || !activeId || strip.scrollWidth <= strip.clientWidth) return;
    const entry = strip.querySelector<HTMLElement>(
      `[data-section-link="${activeId}"]`,
    );
    if (!entry) return;
    const left = entry.offsetLeft - (strip.clientWidth - entry.offsetWidth) / 2;
    strip.scrollTo({ left, behavior: "smooth" });
  }, [activeId]);

  const renderLink = (item: SectionNavItem) => {
    const active = item.id === activeId;
    return (
      <Link
        key={item.id}
        to={item.href}
        data-testid={item.navTestId}
        data-section-link={item.id}
        data-section-destination={item.leavesPage ? "" : undefined}
        title={collapsed ? item.label : undefined}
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
          onSelect?.(item.id, event);
        }}
        className={cn(
          "flex shrink-0 items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors lg:shrink",
          collapsed && "lg:justify-center lg:px-2",
          active
            ? "bg-primary/10 text-primary"
            : "text-muted-foreground hover:bg-secondary hover:text-foreground",
        )}
      >
        <FantasyIcon name={item.icon} size={18} />
        {/* Collapsing hides labels in the rail only; the phone strip keeps
            them, where an icon alone would be the whole navigation. */}
        <span
          className={cn(
            "whitespace-nowrap lg:whitespace-normal",
            collapsed && "lg:hidden",
          )}
        >
          {item.label}
        </span>
      </Link>
    );
  };

  const groupKey = (item: SectionNavItem) =>
    item.group ?? groups[0]?.key ?? "main";

  return (
    <nav
      aria-label={navLabel}
      data-testid={navTestId}
      className={cn(
        // Phone: a strip pinned under the app header, edge to edge.
        "sticky top-[var(--app-header-h,5rem)] z-20 -mx-4 border-b border-border bg-background/95 px-4 py-2 backdrop-blur-sm sm:-mx-6 sm:px-6",
        // Desktop: a rail pinned beside the content.
        "lg:top-[calc(var(--app-header-h,5rem)+1.5rem)] lg:mx-0 lg:grid lg:max-h-[calc(100dvh-var(--app-header-h,5rem)-3rem)] lg:shrink-0 lg:gap-4 lg:overflow-y-auto lg:rounded-xl lg:border lg:bg-card lg:p-3 lg:backdrop-blur-none lg:transition-[width]",
        collapsed ? "lg:w-[3.75rem]" : "lg:w-56",
      )}
    >
      {/* Collapsing makes room beside the content, which only exists from
          `lg` up. */}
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
          aria-label={collapsed ? "Expand navigation" : "Collapse navigation"}
        >
          {collapsed ? "" : "Collapse"}
        </Button>
      </div>
      <div
        ref={stripRef}
        className="flex gap-1 overflow-x-auto [scrollbar-width:none] lg:grid lg:gap-4 lg:overflow-visible"
      >
        {groups.map((group, index) => {
          const entries = items.filter((item) => groupKey(item) === group.key);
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
  );
}
