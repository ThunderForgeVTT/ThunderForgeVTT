import type { ReactNode } from "react";
import { UserRound } from "lucide-react";
import { Link } from "react-router-dom";
import { Checkbox } from "../checkbox";
import { DataTable } from "../data-table/DataTable";
import { Skeleton } from "../skeleton";
import { cn } from "../utils";

export type GalleryView = "grid" | "table";

/** What one thing in the gallery looks like, whatever kind of thing it is. */
export interface GalleryEntry {
  id: string;
  /** Its name, and the link's words. */
  title: string;
  href: string;
  /** The picture's address, or null when it has none. */
  portrait: string | null;
  /** Laid over the picture's corner, such as a made-with-AI mark. */
  portraitMark?: ReactNode;
  /** Drawn with a dashed border: something is still missing here. The
   * entry's words must say what, since a border says nothing to a reader. */
  incomplete?: boolean;
  /** One line under the name, in the grid. */
  summary?: ReactNode;
  /** Tags and other facts, in the grid. */
  facts?: ReactNode;
  /** The one thing most people do next, in the grid. */
  action?: ReactNode;
  /** Everything else: one menu, in both views. */
  menu?: ReactNode;
  testId?: string;
}

export interface GalleryGroup<T> {
  key: string;
  /** Left out for a section that is not grouped. */
  label?: string;
  items: readonly T[];
}

export interface GallerySection<T> {
  key: string;
  title: string;
  /** `card`: large, for the few that matter most. `row`: compact, for many. */
  shape: "card" | "row";
  groups: readonly GalleryGroup<T>[];
  /** Beside the section's title, such as how it is grouped. */
  aside?: ReactNode;
  testId?: string;
}

export interface GalleryColumn<T> {
  key: string;
  label: string;
  cell: (item: T) => ReactNode;
  /** A section where this holds for every item goes without the column. */
  empty?: (item: T) => boolean;
}

export interface GallerySelection {
  selected: ReadonlySet<string>;
  onToggle: (id: string, selected: boolean) => void;
}

export interface GalleryProps<T> {
  /** What the gallery holds, for screen readers: "Actors". */
  label: string;
  sections: readonly GallerySection<T>[];
  entry: (item: T) => GalleryEntry;
  view: GalleryView;
  /** False leaves no picture, and no gap where it was. */
  portraits: boolean;
  /** The table's columns between the name and the menu. */
  columns: readonly GalleryColumn<T>[];
  /** The heading over the names in the table. */
  nameLabel?: string;
  /** Present while choosing several at once. */
  selection?: GallerySelection;
  /** Shown instead when no section holds anything. */
  empty: ReactNode;
  "data-testid"?: string;
}

/**
 * A gallery of things with pictures (spec 132): sections of large cards and
 * compact rows, or the same sections as a table, with the pictures shown or
 * hidden and any number of entries ticked.
 *
 * It holds no state and knows nothing of what it shows. Filtering, sorting
 * and remembering the view belong to the page, which hands in what is left.
 */
export function Gallery<T>(props: GalleryProps<T>) {
  const sections = props.sections
    .map((section) => ({
      ...section,
      groups: section.groups.filter((group) => group.items.length > 0),
    }))
    .filter((section) => section.groups.length > 0);
  if (sections.length === 0) return <>{props.empty}</>;
  return props.view === "table" ? (
    <GalleryTable {...props} sections={sections} />
  ) : (
    <GalleryGrid {...props} sections={sections} />
  );
}

function GalleryGrid<T>({
  sections,
  entry,
  portraits,
  selection,
  "data-testid": testId,
}: GalleryProps<T>) {
  return (
    <div className="@container grid grid-cols-1 gap-10" data-testid={testId}>
      {sections.map((section) => {
        const headingId = `gallery-${section.key}`;
        const Entry = section.shape === "card" ? EntryCard : EntryRow;
        return (
          <section
            key={section.key}
            aria-labelledby={headingId}
            className="grid min-w-0 grid-cols-1 gap-3"
            data-testid={section.testId}
          >
            <SectionHeading id={headingId} section={section} />
            {section.groups.map((group) => (
              <div key={group.key} className="grid min-w-0 grid-cols-1 gap-2">
                {group.label ? (
                  <h4 className="mt-2 text-sm font-semibold wrap-anywhere">
                    {group.label}{" "}
                    <span className="font-normal text-muted-foreground tabular-nums">
                      {group.items.length}
                    </span>
                  </h4>
                ) : null}
                <ul
                  className={cn(
                    "min-w-0",
                    section.shape === "card"
                      ? "relative flex snap-x snap-mandatory gap-3.5 overflow-x-auto p-0.5 @xl:grid @xl:grid-cols-[repeat(auto-fill,minmax(min(100%,18rem),1fr))] @xl:overflow-visible"
                      : "grid grid-cols-[repeat(auto-fill,minmax(min(100%,16.5rem),1fr))] gap-x-6 gap-y-1",
                  )}
                >
                  {group.items.map((item) => {
                    const it = entry(item);
                    return (
                      <Entry
                        key={it.id}
                        entry={it}
                        portraits={portraits}
                        selection={selection}
                      />
                    );
                  })}
                </ul>
              </div>
            ))}
          </section>
        );
      })}
    </div>
  );
}

function SectionHeading<T>({
  id,
  section,
}: {
  id: string;
  section: GallerySection<T>;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
      <h3
        id={id}
        className="min-w-0 text-lg font-semibold text-balance wrap-anywhere"
      >
        {section.title}
      </h3>
      {section.aside}
    </div>
  );
}

interface EntryProps {
  entry: GalleryEntry;
  portraits: boolean;
  selection?: GallerySelection;
}

function EntryCard({ entry, portraits, selection }: EntryProps) {
  return (
    <li
      className={cn(
        "flex min-w-0 shrink-0 basis-[86%] snap-start gap-3.5 rounded-xl border bg-card p-3 text-card-foreground",
        entry.incomplete ? "border-dashed border-foreground" : "border-border",
        selection?.selected.has(entry.id) && "ring-2 ring-ring",
      )}
      data-testid={entry.testId}
    >
      {portraits ? (
        <Portrait entry={entry} className="h-32 w-26 rounded-lg" />
      ) : null}
      <div className="grid min-w-0 flex-1 grid-cols-1 content-start justify-items-start gap-1.5">
        <EntryHead entry={entry} selection={selection} />
        {entry.summary ? (
          <p className="text-sm wrap-anywhere text-muted-foreground">
            {entry.summary}
          </p>
        ) : null}
        {entry.facts}
        {entry.action}
      </div>
    </li>
  );
}

function EntryRow({ entry, portraits, selection }: EntryProps) {
  return (
    <li
      className={cn(
        "flex min-w-0 items-center gap-3 rounded-lg py-2",
        selection?.selected.has(entry.id) && "ring-2 ring-ring",
      )}
      data-testid={entry.testId}
    >
      {portraits ? (
        <Portrait entry={entry} className="size-14 rounded-full" />
      ) : null}
      <div className="grid min-w-0 flex-1 grid-cols-1 justify-items-start gap-0.5">
        <EntryHead entry={entry} selection={selection} />
        {entry.summary ? (
          <p className="text-sm wrap-anywhere text-muted-foreground">
            {entry.summary}
          </p>
        ) : null}
        {entry.facts}
        {entry.action}
      </div>
    </li>
  );
}

function EntryHead({ entry, selection }: Omit<EntryProps, "portraits">) {
  return (
    <div className="flex w-full min-w-0 items-start justify-between gap-1">
      <div className="flex min-w-0 items-start gap-2.5 pt-1">
        <SelectBox entry={entry} selection={selection} />
        <NameLink entry={entry} />
      </div>
      {entry.menu}
    </div>
  );
}

function NameLink({ entry }: { entry: GalleryEntry }) {
  return (
    <Link
      to={entry.href}
      className="min-w-0 rounded-sm font-semibold wrap-anywhere underline-offset-4 hover:underline focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none"
    >
      {entry.title}
    </Link>
  );
}

function SelectBox({ entry, selection }: Omit<EntryProps, "portraits">) {
  if (!selection) return null;
  return (
    <Checkbox
      className="mt-1"
      aria-label={`Select ${entry.title}`}
      checked={selection.selected.has(entry.id)}
      onCheckedChange={(checked) =>
        selection.onToggle(entry.id, checked === true)
      }
    />
  );
}

/** The picture opens the entry for a pointer. The name beside it is the link
 * for everyone else, so this one is not announced or tabbed to twice. */
function Portrait({
  entry,
  className,
}: {
  entry: GalleryEntry;
  className: string;
}) {
  return (
    <div className="relative shrink-0">
      <Link
        to={entry.href}
        tabIndex={-1}
        aria-hidden="true"
        className={cn(
          "grid place-items-center overflow-hidden bg-muted text-muted-foreground",
          className,
        )}
      >
        {entry.portrait ? (
          <img
            src={entry.portrait}
            alt=""
            loading="lazy"
            decoding="async"
            className="size-full object-cover object-top"
          />
        ) : (
          <UserRound className="size-2/5" strokeWidth={1.5} />
        )}
      </Link>
      {entry.portrait ? entry.portraitMark : null}
    </div>
  );
}

function GalleryTable<T>({
  label,
  sections,
  entry,
  portraits,
  columns,
  nameLabel = "Name",
  selection,
  "data-testid": testId,
}: GalleryProps<T>) {
  return (
    <div className="grid grid-cols-1 gap-8" data-testid={testId}>
      {sections.map((section) => {
        const headingId = `gallery-${section.key}`;
        const shown = columns.filter(
          ({ empty }) =>
            !empty ||
            !section.groups.every((group) => group.items.every(empty)),
        );
        const headings = [nameLabel, ...shown.map((c) => c.label), "Actions"];
        return (
          <section
            key={section.key}
            aria-labelledby={headingId}
            className="grid min-w-0 grid-cols-1 gap-3"
            data-testid={section.testId}
          >
            <SectionHeading id={headingId} section={section} />
            <DataTable label={`${label}: ${section.title}`} columns={headings}>
              {section.groups.map((group) => (
                <tbody key={group.key}>
                  {group.label ? (
                    <tr className="border-b border-border bg-secondary/30">
                      <th
                        scope="rowgroup"
                        colSpan={headings.length}
                        className="px-3 py-2 text-left font-semibold"
                      >
                        {group.label}{" "}
                        <span className="font-normal text-muted-foreground tabular-nums">
                          {group.items.length}
                        </span>
                      </th>
                    </tr>
                  ) : null}
                  {group.items.map((item) => {
                    const it = entry(item);
                    return (
                      <tr
                        key={it.id}
                        className={cn(
                          "border-b border-border last:border-b-0",
                          selection?.selected.has(it.id) && "bg-secondary/60",
                        )}
                        data-testid={it.testId}
                      >
                        <th scope="row" className="px-3 py-2 text-left">
                          <div className="flex min-w-36 items-center gap-2.5">
                            <SelectBox entry={it} selection={selection} />
                            {portraits ? (
                              <Portrait
                                entry={{ ...it, portraitMark: undefined }}
                                className="size-9 rounded-full"
                              />
                            ) : null}
                            <NameLink entry={it} />
                          </div>
                        </th>
                        {shown.map((column) => (
                          <td key={column.key} className="px-3 py-2">
                            {column.cell(item)}
                          </td>
                        ))}
                        <td className="px-3 py-2">{it.menu}</td>
                      </tr>
                    );
                  })}
                </tbody>
              ))}
            </DataTable>
          </section>
        );
      })}
    </div>
  );
}

/** The gallery before its entries have arrived. */
export function GallerySkeleton({ label }: { label: string }) {
  return (
    <div role="status" aria-label={`Loading ${label}`} className="grid gap-4">
      <Skeleton className="h-6 w-40" />
      <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,18rem),1fr))] gap-3.5">
        {Array.from({ length: 6 }, (_, i) => (
          <Skeleton key={i} className="h-38 rounded-xl" />
        ))}
      </div>
    </div>
  );
}
