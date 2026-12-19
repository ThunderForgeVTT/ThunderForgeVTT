/**
 * Spec 120 (FR-009, FR-010): a sheet's own words as Markdown.
 *
 * A character's notes, backstory and a Roll for Shoes description live in
 * system data the server stores as plain values and does not render (only an
 * actor's description goes through the server's renderer, spec 105). So they
 * are rendered here, under three rules that hold without a DOM:
 *
 * - **Raw HTML is text.** `marked` passes HTML through by default; here an
 *   HTML block or tag is escaped and shown as written. Nobody writing notes
 *   needs markup, and a player's notes are read by the whole table.
 * - **Only web and mail links.** Anything else (`javascript:`, `data:`, a
 *   path into the app) keeps its words and loses its link. A link opens in a
 *   new tab without access to this one.
 * - **No pictures fetched.** An image is a link to the image, labelled with
 *   its alt text: an external picture would be fetched by every reader, a
 *   tracking pixel aimed at the table. Portraits have their own panel.
 *
 * Headings start at h3, below the sheet region's own heading, and a task
 * list's boxes are drawn, not inputs, so a read-only sheet holds none.
 *
 * In a browser, DOMPurify then runs over the result as a second fence; the
 * first one is this renderer, which is what the unit tests prove.
 */
import DOMPurify from "dompurify";
import { Marked, type Tokens } from "marked";

const ALLOWED_SCHEMES = /^(https?:|mailto:)/i;

const escapeHtml = (text: string): string =>
  text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");

/** The link target if it is a web or mail link; null otherwise. */
export function safeHref(href: string | null | undefined): string | null {
  const trimmed = (href ?? "").trim();
  if (trimmed === "") return null;
  return ALLOWED_SCHEMES.test(trimmed) ? trimmed : null;
}

const anchor = (href: string, inner: string, title?: string | null) =>
  `<a href="${escapeHtml(href)}"${
    title ? ` title="${escapeHtml(title)}"` : ""
  } target="_blank" rel="noopener noreferrer">${inner}</a>`;

const marked = new Marked({
  gfm: true,
  breaks: true,
  async: false,
  renderer: {
    html({ text }: Tokens.HTML | Tokens.Tag) {
      return escapeHtml(text);
    },
    heading({ tokens, depth }: Tokens.Heading) {
      const level = Math.min(6, depth + 2);
      return `<h${level}>${this.parser.parseInline(tokens)}</h${level}>\n`;
    },
    link({ href, title, tokens }: Tokens.Link) {
      const inner = this.parser.parseInline(tokens);
      const safe = safeHref(href);
      return safe ? anchor(safe, inner, title) : inner;
    },
    image({ href, text, title }: Tokens.Image) {
      const label = escapeHtml(text || "picture");
      const safe = safeHref(href);
      return safe ? anchor(safe, label, title) : label;
    },
    checkbox({ checked }: Tokens.Checkbox) {
      return `<span class="sheet-md-task" data-checked="${
        checked ? "true" : "false"
      }" role="img" aria-label="${checked ? "Done" : "Not done"}"></span> `;
    },
  },
});

/** Sheet text as safe HTML; empty for empty text. */
export function renderSheetMarkdown(source: string): string {
  if (source.trim() === "") return "";
  const html = marked.parse(source) as string;
  if (typeof window === "undefined" || !DOMPurify.isSupported) return html;
  return DOMPurify.sanitize(html, {
    ADD_ATTR: ["target"],
    FORBID_TAGS: ["img", "style", "form", "input", "iframe"],
  });
}
