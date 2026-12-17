// Spec 113 (T044): a Wiki.js export to import, for the assistants slice.
//
// `en/` holds a dozen hand-written pages as Wiki.js writes them (front
// matter, folders, an "Also known as" line, page links with locale
// prefixes and anchors, a broken link, two images, two session notes and
// "Relations" sections). `wikiPages()` reads them and derives at least a
// hundred more (an image on every other one, a stated relationship on
// every fifth), deterministically: the same pages, in the same order,
// every run, with no clock and no randomness.
//
//   node apps/web/e2e/fixtures/wikijs/generate.mjs   # prints a summary
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "en");

/** How many pages to derive beyond the hand-written ones. */
export const DERIVED = 108;

/** A tiny PNG every image reference uploads. */
export const PNG_BASE64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

function files(dir) {
  return readdirSync(dir)
    .sort()
    .flatMap((name) => {
      const at = join(dir, name);
      return statSync(at).isDirectory() ? files(at) : [at];
    });
}

/** Front matter and body of one Wiki.js Markdown page. */
export function parsePage(path, text) {
  const match = /^---\n([\s\S]*?)\n---\n?([\s\S]*)$/.exec(text);
  const meta = {};
  let body = text;
  if (match) {
    for (const line of match[1].split("\n")) {
      const at = line.indexOf(":");
      if (at > 0) meta[line.slice(0, at).trim()] = line.slice(at + 1).trim();
    }
    body = match[2];
  }
  const tags = (meta.tags ?? "")
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);
  let aliases = [];
  body = body.replace(/^Also known as: (.+)\n\n?/m, (_, names) => {
    aliases = names.split(",").map((n) => n.trim());
    return "";
  });
  const relations = [];
  body = body.replace(/\n## Relations\n((?:- .+\n?)+)/, (_, lines) => {
    for (const line of lines.trim().split("\n")) {
      const rel = /^- ([^:]+): \[[^\]]*\]\(([^)]+)\)/.exec(line);
      if (rel) relations.push({ type: rel[1].trim(), path: rel[2].trim() });
    }
    return "\n";
  });
  const images = [...body.matchAll(/!\[[^\]]*\]\((\/uploads\/[^)]+)\)/g)].map(
    (m) => m[1],
  );
  const segments = path.split("/");
  return {
    path,
    parentPath: segments.length > 3 ? segments.slice(0, -1).join("/") : null,
    title: meta.title ?? segments[segments.length - 1],
    hidden: meta.published === "false",
    tags,
    aliases,
    relations,
    images,
    session: tags.includes("session"),
    playedOn: meta.date ?? null,
    content: body.trim() + "\n",
  };
}

/** The hand-written pages, as paths like `/en/people/mother-hesk`. */
export function handWritten() {
  return files(ROOT).map((file) => {
    const rel = relative(ROOT, file).split(sep).join("/").replace(/\.md$/, "");
    return parsePage(`/en/${rel}`, readFileSync(file, "utf8"));
  });
}

const FIRST = [
  "Ada",
  "Bram",
  "Cora",
  "Dain",
  "Edda",
  "Finn",
  "Gale",
  "Hollis",
  "Ivo",
];
const TRADE = ["Miller", "Weaver", "Cooper", "Tanner", "Chandler", "Fletcher"];

/** Every page: the hand-written ones, then the derived villagers. */
export function wikiPages() {
  const pages = handWritten();
  for (let i = 0; i < DERIVED; i += 1) {
    const name = `${FIRST[i % FIRST.length]} ${TRADE[i % TRADE.length]} ${i + 1}`;
    const slug = name.toLowerCase().replaceAll(" ", "-");
    const prev =
      i === 0
        ? null
        : `${FIRST[(i - 1) % FIRST.length]} ${TRADE[(i - 1) % TRADE.length]} ${i}`;
    const prevSlug = prev?.toLowerCase().replaceAll(" ", "-");
    const lines = [
      `${name} lives in [Millbrook](/en/places/millbrook) and drinks at`,
      `[the Cauldron](/en/places/cracked-cauldron#taproom).`,
    ];
    if (prev) lines.push(`Neighbour of [${prev}](/en/people/${prevSlug}).`);
    const images = i % 2 === 0 ? [`/uploads/${slug}.png`] : [];
    if (images.length > 0) lines.unshift(`![${name}](${images[0]})`, "");
    const relations =
      i % 5 === 0
        ? [
            i % 10 === 0
              ? { type: "Located in", path: "/en/places/millbrook" }
              : { type: "Member of", path: "/en/factions/humming-order" },
          ]
        : [];
    const page = {
      path: `/en/people/${slug}`,
      parentPath: "/en/people",
      title: name,
      hidden: i % 10 === 9,
      tags: ["people", i % 2 === 0 ? "villager" : "trader"],
      aliases:
        i % 4 === 0
          ? [
              `${FIRST[i % FIRST.length]} the ${TRADE[i % TRADE.length]} ${i + 1}`,
            ]
          : [],
      relations,
      images,
      session: false,
      playedOn: null,
      content: lines.join("\n") + "\n",
    };
    pages.push(page);
  }
  return pages;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const pages = wikiPages();
  const count = (f) => pages.filter(f).length;
  console.log(
    `${pages.length} pages: ${count((p) => p.session)} session notes, ` +
      `${count((p) => p.hidden)} unpublished, ${pages.reduce((n, p) => n + p.images.length, 0)} images, ` +
      `${pages.reduce((n, p) => n + p.relations.length, 0)} stated relationships`,
  );
}
