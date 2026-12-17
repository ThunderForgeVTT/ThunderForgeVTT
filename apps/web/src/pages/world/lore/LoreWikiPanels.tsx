import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router-dom";
import {
  addLoreAlias,
  getLoreUnlinkedMentions,
  linkLoreMention,
  removeLoreAlias,
  type LoreAliasRecord,
  type LoreMentionRecord,
} from "@/api/lore";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { useResetOnChange } from "@/hooks/useResetOnChange";

type Heading = { id: string; text: string; level: number };

/** The rendered text's h2 and h3 headings, in order. */
export function headingsIn(root: ParentNode | null): Heading[] {
  if (!root) return [];
  return Array.from(root.querySelectorAll<HTMLElement>("h2[id], h3[id]")).map(
    (h) => ({
      id: h.id,
      text: h.textContent?.trim() ?? "",
      level: h.tagName === "H3" ? 3 : 2,
    }),
  );
}

/**
 * Spec 108 (FR-010): contents built from the entry's headings. It marks
 * the heading being read, and stays out of the way when an entry has
 * fewer than two headings to choose between.
 */
export function LoreContents({ html }: { html: string }) {
  // The headings come from the same HTML the renderer sets, so they are
  // derived from it here rather than read back out of the page.
  const headings = useMemo(
    () =>
      typeof DOMParser === "undefined"
        ? []
        : headingsIn(new DOMParser().parseFromString(html, "text/html")),
    [html],
  );
  const [active, setActive] = useState<string | null>(null);

  useEffect(() => {
    if (headings.length < 2 || typeof IntersectionObserver === "undefined") {
      return;
    }
    const observer = new IntersectionObserver(
      (seen) => {
        const top = seen
          .filter((e) => e.isIntersecting)
          .sort(
            (a, b) => a.boundingClientRect.top - b.boundingClientRect.top,
          )[0];
        if (top) setActive(top.target.id);
      },
      { rootMargin: "0px 0px -70% 0px" },
    );
    headings.forEach((h) => {
      const el = document.getElementById(h.id);
      if (el) observer.observe(el);
    });
    return () => observer.disconnect();
  }, [headings]);

  if (headings.length < 2) return null;
  const list = (
    <ol className="grid gap-1 text-sm">
      {headings.map((h) => (
        <li key={h.id} className={h.level === 3 ? "pl-3" : undefined}>
          <a
            href={`#${h.id}`}
            aria-current={active === h.id ? "location" : undefined}
            className={
              active === h.id
                ? "font-medium text-primary"
                : "text-muted-foreground hover:text-foreground"
            }
            onClick={(event) => {
              event.preventDefault();
              document.getElementById(h.id)?.scrollIntoView({ block: "start" });
              history.replaceState(null, "", `#${h.id}`);
              setActive(h.id);
            }}
          >
            {h.text}
          </a>
        </li>
      ))}
    </ol>
  );
  return (
    <nav aria-label="Contents" data-testid="lore-contents">
      {/* Collapsed above the text, open beside it on a wide page. */}
      <details className="rounded-lg border p-3 min-[90rem]:hidden">
        <summary className="cursor-pointer text-sm font-semibold">
          Contents
        </summary>
        <div className="pt-2">{list}</div>
      </details>
      <div className="hidden min-[90rem]:sticky min-[90rem]:top-4 min-[90rem]:block">
        <h2 className="mb-2 text-sm font-semibold">Contents</h2>
        {list}
      </div>
    </nav>
  );
}

/** Spec 108 (FR-015): the other names a link may use for this entry. */
export function LoreAliasesEditor({
  loreEntryId,
  aliases,
  onChange,
}: {
  loreEntryId: string;
  aliases: LoreAliasRecord[];
  onChange: (aliases: LoreAliasRecord[]) => void;
}) {
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const add = async () => {
    const alias = draft.trim();
    if (!alias) return;
    try {
      const made = await addLoreAlias(loreEntryId, alias);
      onChange(
        [...aliases, made].sort((a, b) => a.alias.localeCompare(b.alias)),
      );
      setDraft("");
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not add that name.");
    }
  };
  return (
    <Card className="grid gap-3 p-4" data-testid="lore-aliases">
      <div>
        <h2 className="font-semibold">Also known as</h2>
        <p className="text-sm text-muted-foreground">
          Links using any of these names lead here.
        </p>
      </div>
      {aliases.length > 0 ? (
        <ul className="flex flex-wrap gap-2">
          {aliases.map((a) => (
            <li
              key={a.id}
              className="flex items-center gap-1 rounded-full border px-3 py-0.5 text-sm"
            >
              <span>{a.alias}</span>
              <button
                type="button"
                aria-label={`Remove the name ${a.alias}`}
                className="text-muted-foreground hover:text-foreground"
                onClick={async () => {
                  await removeLoreAlias(a.id);
                  onChange(aliases.filter((x) => x.id !== a.id));
                }}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <Input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="Another name"
          aria-label="Another name for this entry"
          data-testid="lore-alias-input"
          maxLength={120}
        />
        <Button type="submit" variant="secondary" disabled={!draft.trim()}>
          Add
        </Button>
      </form>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </Card>
  );
}

/**
 * Spec 108 (FR-016): entries naming this one without linking to it, each
 * made a link in one step. Whoever runs the world sees it.
 */
export function LoreUnlinkedMentions({
  worldId,
  loreEntryId,
  refreshKey,
}: {
  worldId: string;
  loreEntryId: string;
  /** Changes when the entry's names do, so the list is asked again. */
  refreshKey: string;
}) {
  const [mentions, setMentions] = useState<LoreMentionRecord[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useResetOnChange(`${loreEntryId}|${refreshKey}`, () => setMentions(null));
  useEffect(() => {
    let live = true;
    getLoreUnlinkedMentions(loreEntryId)
      .then((found) => live && setMentions(found))
      .catch(() => live && setMentions([]));
    return () => {
      live = false;
    };
  }, [loreEntryId, refreshKey]);

  if (!mentions || mentions.length === 0) return null;
  return (
    <Card className="grid gap-3 p-4" data-testid="lore-unlinked-mentions">
      <h2 className="font-semibold">Mentioned without a link</h2>
      <ul className="grid gap-3">
        {mentions.map((m) => {
          const key = `${m.sourceEntry.id}:${m.occurrence}`;
          return (
            <li key={key} className="grid gap-1">
              <Link
                to={`/world/${worldId}/lore/${m.sourceEntry.id}/view`}
                className="text-sm font-medium text-primary hover:underline"
              >
                {m.sourceEntry.title}
              </Link>
              <p className="text-sm text-muted-foreground">“{m.sentence}”</p>
              <div>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={busy !== null}
                  data-testid="lore-link-mention"
                  onClick={async () => {
                    setBusy(key);
                    try {
                      await linkLoreMention({
                        sourceEntryId: m.sourceEntry.id,
                        targetEntryId: loreEntryId,
                        occurrence: m.occurrence,
                        expectedCurrentRevisionId: m.expectedRevisionId,
                      });
                    } finally {
                      // Occurrences count again after any save; ask afresh.
                      const found = await getLoreUnlinkedMentions(
                        loreEntryId,
                      ).catch(() => []);
                      setMentions(found);
                      setBusy(null);
                    }
                  }}
                >
                  Make it a link
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
    </Card>
  );
}
