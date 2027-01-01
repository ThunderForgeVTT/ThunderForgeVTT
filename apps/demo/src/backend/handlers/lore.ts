/**
 * The lore wiki (spec 012, spec 031's tree and tags), by the server's rules.
 *
 * Every member reads every entry. The Game Master is Owner of all of them;
 * the player holds whatever the entry's ownership block grants them, and
 * Viewer otherwise. Editing needs Editor, deleting needs Owner, and writing a
 * new entry or changing who may touch one is the Game Master's alone.
 *
 * An entry's revisions and explicit grants are kept on the entry itself
 * (`revisions`, `permissions`): the world is one object, and a key the schema
 * does not know is never sent.
 */
import { GraphQLError } from "graphql";
import { DEMO_PLAYER, DEMO_USER } from "../../seed/world";
import { viewerIsGm, viewerUser, visibleActors } from "../actors";
import { now } from "../events";
import {
  contentForReader,
  entriesLinkingTo,
  renderLore,
  slugFor,
  type LinkKind,
} from "../lore";
import { revealsOf, shownToPlayer } from "../reveals";
import { demoState, markChanged, type DemoState, type Row } from "../state";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Handler = (args: Args) => unknown;

const LEVELS = ["VIEWER", "EDITOR", "OWNER"] as const;
type Level = (typeof LEVELS)[number];

const MAX_TAG = 64;
const LINK_TARGET_LIMIT = 20;

function forbidden(message: string, code?: string): never {
  throw new GraphQLError(message, code ? { extensions: { code } } : undefined);
}

function grants(entry: Row): Row[] {
  if (!Array.isArray(entry.permissions)) entry.permissions = [];
  return entry.permissions as Row[];
}

function revisions(entry: Row): Row[] {
  if (!Array.isArray(entry.revisions)) entry.revisions = [];
  return entry.revisions as Row[];
}

/** The viewer's effective level on an entry (FR-003). */
export function loreLevel(state: DemoState, entry: Row): Level {
  if (viewerIsGm(state)) return "OWNER";
  const own = grants(entry).find((g) => g.userId === viewerUser(state).id);
  return (own?.level as Level | undefined) ?? "VIEWER";
}

function findEntry(
  state: DemoState,
  id: string,
  missing = "Lore entry not found",
): Row {
  return state.lore.find((e) => e.id === id) ?? forbidden(missing);
}

function need(state: DemoState, entry: Row, level: Level, code?: string): void {
  if (LEVELS.indexOf(loreLevel(state, entry)) < LEVELS.indexOf(level)) {
    forbidden("You do not have sufficient permission on this lore entry", code);
  }
}

function needDm(state: DemoState, what: string): void {
  if (!viewerIsGm(state)) {
    forbidden(`Only the DM (Owner or GM) may ${what}`);
  }
}

/**
 * The entry as this viewer is sent it. `renderedHtml` and `linkedFrom` are
 * worked out on read, as the server does, and only when the query asks.
 */
export function loreView(state: DemoState, entry: Row): Row {
  const gm = viewerIsGm(state);
  return {
    id: entry.id,
    worldId: entry.worldId,
    title: entry.title,
    slug: entry.slug,
    content: contentForReader(String(entry.content ?? ""), gm),
    currentRevisionId: entry.currentRevisionId ?? null,
    createdBy: entry.createdBy,
    createdAt: entry.createdAt,
    updatedAt: entry.updatedAt,
    parentId: entry.parentId ?? null,
    hidden: Boolean(entry.hidden),
    // Spec 108 (US1).
    cover: entry.cover ?? null,
    lead: entry.lead ?? null,
    dropCap: Boolean(entry.dropCap),
    // Spec 108 (US2).
    aliases: [...((entry.aliases as Row[] | undefined) ?? [])],
    // Spec 108 (US3), 132: only a seeded place or faction has a kind.
    kind: entry.kind ?? null,
    infobox: null,
    // Spec 108 (US5): dated as seeded; off the map.
    dateStart: entry.dateStart ?? null,
    dateEnd: entry.dateEnd ?? null,
    mapPin: null,
    lastCameUpIn: null,
    moderated: false,
    moderationCaseId: null,
    tags: [...((entry.tags as string[] | undefined) ?? [])].sort(),
    myPermissionLevel: loreLevel(state, entry),
    shownTo: () =>
      gm ? revealsOf(state, "LORE_ENTRY", entry.id as string) : [],
    renderedHtml: () => renderLore(state, String(entry.content ?? ""), gm),
    linkedFrom: () =>
      entriesLinkingTo(state, "LORE_ENTRY", entry.id as string, gm).map((e) =>
        loreView(state, e),
      ),
  };
}

/** Every entry with a resolved link to an actor, as `loreLinkedFrom`. */
export function loreLinkingToActor(state: DemoState, actorId: string): Row[] {
  return entriesLinkingTo(state, "ACTOR", actorId, viewerIsGm(state)).map(
    (entry) => loreView(state, entry),
  );
}

function revisionView(state: DemoState, revision: Row): Row {
  const gm = viewerIsGm(state);
  return {
    ...revision,
    // No assistant reaches the demo: a person wrote every revision.
    viaAssistant: false,
    renderedHtml: () =>
      renderLore(state, String(revision.contentMarkdown ?? ""), gm),
  };
}

function appendRevision(
  state: DemoState,
  entry: Row,
  content: string,
  restoredFrom: string | null = null,
): void {
  const revision: Row = {
    id: crypto.randomUUID(),
    loreEntryId: entry.id,
    contentMarkdown: content,
    authorId: viewerUser(state).id,
    restoredFromRevisionId: restoredFrom,
    createdAt: now(),
  };
  revisions(entry).push(revision);
  entry.content = content;
  entry.currentRevisionId = revision.id;
}

/** The server's tag: one space between words, lower case. */
function normaliseTag(tag: string): string {
  const clean = tag.split(/\s+/).filter(Boolean).join(" ").toLowerCase();
  if (clean.length === 0 || [...clean].length > MAX_TAG) {
    forbidden("a tag needs at least one character and at most 64");
  }
  return clean;
}

/** Shared by the seed, which writes its entries the way a GM would. */
export function newLoreEntry(
  state: DemoState,
  title: string,
  content: string,
  createdBy: string = DEMO_USER.id,
): Row {
  const at = now();
  const entry: Row = {
    id: crypto.randomUUID(),
    worldId: state.world.id,
    title,
    slug: slugFor(state, title),
    content: "",
    currentRevisionId: null,
    createdBy,
    createdAt: at,
    updatedAt: at,
    parentId: null,
    tags: [],
    revisions: [],
    permissions: [],
  };
  if (content !== "") appendRevision(state, entry, content);
  state.lore.push(entry);
  return entry;
}

function members(): string[] {
  return [DEMO_USER.id, DEMO_PLAYER.id];
}

/** Spec 105 (R4): a hidden entry is the Game Master's until shown. */
export function visibleLore(state: DemoState): Row[] {
  const gm = viewerIsGm(state);
  return state.lore.filter(
    (e) =>
      gm || !e.hidden || shownToPlayer(state, "LORE_ENTRY", e.id as string),
  );
}

const field = (key: string, label: string, gmOnly = false) => ({
  key,
  label,
  gmOnly,
});

/** Spec 108 (US3): as the server lists them, for a player. */
const DEMO_LORE_KINDS = [
  {
    key: "location",
    name: "Location",
    builtIn: true,
    fields: [
      field("region", "Region"),
      field("type", "Type"),
      field("population", "Population"),
      field("ruler", "Ruled by"),
    ],
  },
  {
    key: "person",
    name: "Person",
    builtIn: true,
    fields: [
      field("role", "Role"),
      field("ancestry", "Ancestry"),
      field("home", "Home"),
      field("allegiance", "Allegiance"),
      field("status", "Status"),
    ],
  },
  {
    key: "faction",
    name: "Faction",
    builtIn: true,
    fields: [
      field("leader", "Leader"),
      field("seat", "Seat"),
      field("goal", "Known goal"),
      field("allies", "Allies"),
      field("rivals", "Rivals"),
    ],
  },
  {
    key: "item",
    name: "Item",
    builtIn: true,
    fields: [
      field("type", "Type"),
      field("maker", "Made by"),
      field("holder", "Held by"),
      field("value", "Value"),
    ],
  },
  {
    key: "event",
    name: "Event",
    builtIn: true,
    fields: [
      field("when", "When"),
      field("where", "Where"),
      field("who", "Who"),
      field("outcome", "Outcome"),
    ],
  },
];

/** Spec 113: the eight kinds of relationship every world has. */
const BUILT_IN_RELATIONSHIP_TYPES = (
  [
    ["member_of", "member of", "has member"],
    ["ally_of", "ally of", null],
    ["enemy_of", "enemy of", null],
    ["located_in", "located in", "location of"],
    ["parent_of", "parent of", "child of"],
    ["rules", "rules", "ruled by"],
    ["worships", "worships", "worshipped by"],
    ["serves", "serves", "served by"],
  ] as const
).map(([key, forward, reverse]) => ({
  key,
  forward,
  reverse,
  bothWays: reverse === null,
  builtIn: true,
  retired: false,
}));

export const loreQueries: Record<string, Handler> = {
  // Spec 105 (FR-022): what links to a thing. The demo's only linking
  // texts are lore entries, read in this viewer's view.
  backlinks: ({ worldId, kind, id }) => {
    const state = demoState();
    const gm = viewerIsGm(state);
    const visible = new Set(visibleLore(state).map((e) => e.id));
    return entriesLinkingTo(state, kind as LinkKind, String(id), gm)
      .filter((entry) => visible.has(entry.id) && entry.id !== id)
      .map((entry) => ({
        kind: "LORE_ENTRY",
        id: entry.id,
        title: entry.title,
        href: `/world/${String(worldId)}/lore/${String(entry.id)}/view`,
      }));
  },
  // Spec 108 (FR-017): a link's preview, only of what the reader sees.
  loreLinkPreview: ({ loreEntryId }) => {
    const state = demoState();
    const gm = viewerIsGm(state);
    const entry = visibleLore(state).find((e) => e.id === loreEntryId);
    if (!entry) return null;
    const words = contentForReader(String(entry.content ?? ""), gm)
      .replace(/^:::.*$/gm, "")
      .replace(/\[\[([^\]|]*\|)?([^\]]*)\]\]/g, "$2")
      .replace(/[#*_>`]/g, "")
      .replace(/\s+/g, " ")
      .trim();
    return {
      loreEntryId: entry.id,
      title: entry.title,
      excerpt: words.length > 240 ? `${words.slice(0, 240).trimEnd()}…` : words,
      cover: entry.cover ?? null,
    };
  },
  // Spec 108: the demo's lore is tidy; upkeep and mentions have nothing.
  loreUpkeep: () => ({
    wanted: [],
    orphans: [],
    staleDrafts: [],
    duplicateTitles: [],
  }),
  loreUnlinkedMentions: () => [],
  // Spec 108 (US3, US4): the built-in kinds, no secrets shown, no notes.
  worldLoreKinds: () => DEMO_LORE_KINDS,
  loreSecrets: () => ({ secrets: [], log: [] }),
  myLoreNote: () => null,
  // Spec 108 (US5): the plain calendar, nothing pinned.
  worldCalendar: (variables) => ({
    id: (variables as { worldId?: string }).worldId ?? "demo",
    isDefault: true,
    months: Array.from({ length: 12 }, (_, i) => ({
      name: `Month ${i + 1}`,
      days: 30,
    })),
    eras: [],
  }),
  worldLorePins: () => [],
  // Spec 108 (US5): the seeded recaps, the latest first, each rendered for
  // this reader as an entry's text is.
  worldSessionRecaps: () => {
    const state = demoState();
    const gm = viewerIsGm(state);
    return [...(state.recaps ?? [])]
      .sort((a, b) => Number(b.number) - Number(a.number))
      .map((recap) => ({
        id: recap.id,
        number: recap.number,
        title: recap.title,
        playedOn: recap.playedOn ?? null,
        body: contentForReader(String(recap.body ?? ""), gm),
        bodyHtml: renderLore(state, String(recap.body ?? ""), gm),
      }));
  },
  worldLoreEntries: () => {
    const state = demoState();
    return [...visibleLore(state)]
      .sort((a, b) =>
        String(a.title).localeCompare(String(b.title), undefined, {
          sensitivity: "base",
        }),
      )
      .map((entry) => loreView(state, entry));
  },
  // Spec 113: lore links itself on a server. The demo's lore is read-only,
  // so it reads as a world with nothing linked for you, no proposals and no
  // relationships yet, with the built-in kinds of relationship.
  loreAutoLink: () => true,
  loreAutoLinks: () => [],
  loreLinkProposals: () => [],
  loreImportSource: () => null,
  loreEntryRelationships: () => [],
  worldLoreRelationshipTypes: () => BUILT_IN_RELATIONSHIP_TYPES,
  worldLoreGraph: () => {
    const state = demoState();
    return {
      nodes: [...visibleLore(state)].map((entry) => ({
        entry: loreView(state, entry),
        kind: (entry.kind as string | null | undefined) ?? null,
      })),
      edges: [],
      types: [],
    };
  },
  // Spec 105 (FR-011): an entry's address is its id; an old link may still
  // carry its slug.
  loreEntry: ({ slug }) => {
    const state = demoState();
    const lore = visibleLore(state);
    const entry =
      lore.find((e) => e.id === slug) ?? lore.find((e) => e.slug === slug);
    return entry ? loreView(state, entry) : null;
  },
  // Spec 105 (FR-008): titles and text, recently changed first.
  searchLore: ({ query }) => {
    const state = demoState();
    const wanted = String(query ?? "")
      .trim()
      .toLowerCase();
    if (wanted === "") return [];
    return visibleLore(state)
      .filter((e) =>
        `${String(e.title)}\n${String(e.content ?? "")}`
          .toLowerCase()
          .includes(wanted),
      )
      .sort((a, b) => String(b.updatedAt).localeCompare(String(a.updatedAt)))
      .slice(0, 50)
      .map((entry) => {
        const text = String(entry.content ?? "")
          .replace(/\[\[([^\]|]*)(?:\|([^\]]*))?\]\]/g, (_, t, l) => l ?? t)
          .replace(/[#*_>`]/g, "")
          .replace(/\s+/g, " ")
          .trim();
        const at = text.toLowerCase().indexOf(wanted);
        const start = Math.max(0, at - 60);
        const excerpt =
          (start > 0 ? "…" : "") +
          text.slice(start, start + 160) +
          (start + 160 < text.length ? "…" : "");
        return { entry: loreView(state, entry), excerpt };
      });
  },
  loreEntryRevisions: ({ loreEntryId }) => {
    const state = demoState();
    const entry = findEntry(state, loreEntryId);
    return [...revisions(entry)]
      .reverse()
      .map((revision) => revisionView(state, revision));
  },
  loreLinkTargets: ({ prefix }) => {
    const state = demoState();
    const wanted = String(prefix ?? "")
      .trim()
      .toLowerCase();
    const starts = (text: unknown) =>
      String(text).toLowerCase().startsWith(wanted);
    return [
      ...state.lore
        .filter((e) => starts(e.title))
        .map((e) => ({ id: e.id, title: e.title, kind: "LORE_ENTRY" })),
      ...visibleActors(state)
        .filter((a) => starts(a.label))
        .map((a) => ({ id: a.id, title: a.label, kind: "ACTOR" })),
    ]
      .sort((a, b) => String(a.title).localeCompare(String(b.title)))
      .slice(0, LINK_TARGET_LIMIT);
  },
  loreEntryPermissions: ({ loreEntryId }) => {
    const state = demoState();
    needDm(state, "view or change a lore entry's ownership block");
    return grants(findEntry(state, loreEntryId));
  },
};

export const loreMutations: Record<string, Handler> = {
  createLoreEntry: ({ input }) => {
    const state = demoState();
    needDm(state, "create lore entries");
    const title = String(input.title ?? "").trim();
    if (title === "") forbidden("A lore entry needs a title");
    const entry = newLoreEntry(
      state,
      title,
      (input.content as string | null | undefined) ?? "",
      viewerUser(state).id,
    );
    entry.hidden = Boolean(input.hidden);
    markChanged();
    return loreView(state, entry);
  },

  // Spec 105 (R4): the Game Master's alone.
  setLoreEntryHidden: ({ loreEntryId, hidden }) => {
    const state = demoState();
    needDm(state, "hide or show lore entries");
    const entry = findEntry(state, loreEntryId);
    entry.hidden = Boolean(hidden);
    markChanged();
    return loreView(state, entry);
  },

  updateLoreEntry: ({ input }) => {
    const state = demoState();
    const entry = findEntry(state, input.loreEntryId);
    need(state, entry, "EDITOR", "FORBIDDEN");
    if (input.content != null) {
      if (
        (input.expectedCurrentRevisionId ?? null) !==
        (entry.currentRevisionId ?? null)
      ) {
        forbidden(
          "This entry was changed since you opened it. Reload it to see the newer version.",
          "CONFLICT",
        );
      }
      if (input.content !== entry.content) {
        appendRevision(state, entry, input.content);
      }
    }
    if (input.title != null && input.title !== entry.title) {
      entry.title = input.title;
      entry.slug = slugFor(state, input.title, entry.id as string);
    }
    entry.updatedAt = now();
    markChanged();
    return loreView(state, entry);
  },

  deleteLoreEntry: ({ loreEntryId }) => {
    const state = demoState();
    const entry = findEntry(state, loreEntryId);
    need(state, entry, "OWNER", "FORBIDDEN");
    for (const child of state.lore) {
      if (child.parentId === entry.id) child.parentId = entry.parentId ?? null;
    }
    state.lore.splice(state.lore.indexOf(entry), 1);
    // Spec 132: nobody lives in, or belongs to, what is no longer there.
    for (const actor of state.actors) {
      const belongs = actor.belongs as Record<string, Row> | undefined;
      if (!belongs) continue;
      actor.belongs = Object.fromEntries(
        Object.entries(belongs).filter(
          ([, kept]) => kept?.loreEntryId !== entry.id,
        ),
      );
    }
    markChanged();
    return true;
  },

  restoreLoreRevision: ({ revisionId }) => {
    const state = demoState();
    const entry =
      state.lore.find((e) => revisions(e).some((r) => r.id === revisionId)) ??
      forbidden("Lore revision not found");
    need(state, entry, "EDITOR", "FORBIDDEN");
    const revision = revisions(entry).find((r) => r.id === revisionId)!;
    appendRevision(
      state,
      entry,
      String(revision.contentMarkdown),
      revision.id as string,
    );
    entry.updatedAt = now();
    markChanged();
    return loreView(state, entry);
  },

  moveLoreEntry: ({ input }) => {
    const state = demoState();
    const entry = findEntry(state, input.loreEntryId, "lore entry not found");
    need(state, entry, "EDITOR");
    const parentId = (input.parentId as string | null | undefined) ?? null;
    if (parentId !== null) {
      const parent = state.lore.find((e) => e.id === parentId);
      if (!parent) {
        forbidden(
          "a lore entry can only sit under another entry in the same world",
        );
      }
      // Walk up from the new parent: meeting the entry means a loop.
      for (let at: Row | undefined = parent; at;) {
        if (at.id === entry.id) {
          forbidden(
            "that move would put the entry inside itself",
            "LORE_CYCLE",
          );
        }
        at = at.parentId
          ? state.lore.find((e) => e.id === at!.parentId)
          : undefined;
      }
    }
    entry.parentId = parentId;
    entry.updatedAt = now();
    markChanged();
    return loreView(state, entry);
  },

  addLoreTag: ({ input }) => {
    const state = demoState();
    const entry = findEntry(state, input.loreEntryId);
    need(state, entry, "EDITOR");
    const tag = normaliseTag(String(input.tag));
    const tags = new Set((entry.tags as string[] | undefined) ?? []);
    tags.add(tag);
    entry.tags = [...tags].sort();
    markChanged();
    return entry.tags;
  },

  removeLoreTag: ({ input }) => {
    const state = demoState();
    const entry = findEntry(state, input.loreEntryId);
    need(state, entry, "EDITOR");
    const tag = normaliseTag(String(input.tag));
    entry.tags = ((entry.tags as string[] | undefined) ?? [])
      .filter((t) => t !== tag)
      .sort();
    markChanged();
    return entry.tags;
  },

  setLorePermission: ({ input }) => {
    const state = demoState();
    needDm(state, "view or change a lore entry's ownership block");
    const entry = findEntry(state, input.loreEntryId);
    if (!members().includes(input.userId)) {
      forbidden("That user is not a member of this world");
    }
    const rows = grants(entry);
    let row = rows.find((g) => g.userId === input.userId);
    if (!row) {
      row = { loreEntryId: entry.id, userId: input.userId };
      rows.push(row);
    }
    Object.assign(row, { level: input.level, updatedAt: now() });
    markChanged();
    return row;
  },

  removeLorePermission: ({ loreEntryId, userId }) => {
    const state = demoState();
    needDm(state, "view or change a lore entry's ownership block");
    const rows = grants(findEntry(state, loreEntryId));
    const index = rows.findIndex((g) => g.userId === userId);
    if (index < 0) return false;
    rows.splice(index, 1);
    markChanged();
    return true;
  },
};
