import { describe, expect, it } from "vitest";
import { renderSheetMarkdown, safeHref } from "../sheetMarkdown";

/**
 * Spec 120 FR-009, FR-010, SC-003: a sheet's own words (notes, backstory, a
 * Roll for Shoes description) as Markdown, with nothing in them able to run
 * or to reach out of the page. Run in node, with no DOM: the guarantee is
 * the renderer's, not DOMPurify's, which is a second fence in the browser.
 */

describe("renderSheetMarkdown", () => {
  it("renders headings, emphasis, lists, quotes and code", () => {
    const html = renderSheetMarkdown(
      "## Allies\n\n**Mirt** and *Laeral*\n\n- one\n- two\n\n> said\n\n`code`",
    );
    expect(html).toContain(">Allies</h4>");
    expect(html).toContain("<strong>Mirt</strong>");
    expect(html).toContain("<em>Laeral</em>");
    expect(html).toContain("<li>one</li>");
    expect(html).toContain("<blockquote>");
    expect(html).toContain("<code>code</code>");
    expect(html).not.toContain("**");
    expect(html).not.toContain("##");
  });

  it("starts headings below the sheet's own, never above h3", () => {
    expect(renderSheetMarkdown("# Top")).toContain("<h3");
    expect(renderSheetMarkdown("###### Deep")).toContain("<h6");
  });

  it("escapes raw HTML rather than rendering it", () => {
    const html = renderSheetMarkdown(
      'before <script>alert(1)</script> <img src=x onerror="alert(2)"> <b>bold</b>',
    );
    expect(html).not.toContain("<script");
    expect(html).not.toContain("<img");
    expect(html).not.toContain("<b>");
    expect(html).toContain("&lt;script&gt;");
    expect(html).toContain("&lt;b&gt;bold&lt;/b&gt;");
  });

  it("escapes an HTML block too", () => {
    const html = renderSheetMarkdown('<div onclick="x()">\nhi\n</div>');
    expect(html).not.toMatch(/<div/);
    expect(html).toContain("&lt;div");
  });

  it("keeps web and mail links, opening a new tab without the opener", () => {
    const html = renderSheetMarkdown(
      "[map](https://example.org/a) [mail](mailto:gm@example.org)",
    );
    expect(html).toContain('href="https://example.org/a"');
    expect(html).toContain('href="mailto:gm@example.org"');
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
  });

  it("drops a script or data link, keeping its words", () => {
    const html = renderSheetMarkdown(
      "[click](javascript:alert(1)) [data](data:text/html;base64,PHNjcmlwdD4=) [rel](/world/1)",
    );
    expect(html).not.toContain("href");
    expect(html).toContain("click");
    expect(html).toContain("data");
  });

  it("draws an image as a link to it, never fetching it", () => {
    const html = renderSheetMarkdown("![the map](https://example.org/m.png)");
    expect(html).not.toContain("<img");
    expect(html).toContain('href="https://example.org/m.png"');
    expect(html).toContain("the map");
  });

  it("draws a task list without inputs", () => {
    const html = renderSheetMarkdown("- [x] done\n- [ ] not yet");
    expect(html).not.toContain("<input");
    expect(html).toContain('data-checked="true"');
    expect(html).toContain('data-checked="false"');
  });

  it("is empty for empty text", () => {
    expect(renderSheetMarkdown("   ")).toBe("");
  });
});

describe("safeHref", () => {
  it("allows http, https and mailto only", () => {
    expect(safeHref("https://a.b")).toBe("https://a.b");
    expect(safeHref("http://a.b")).toBe("http://a.b");
    expect(safeHref("mailto:x@y.z")).toBe("mailto:x@y.z");
    expect(safeHref(" JavaScript:alert(1)")).toBeNull();
    expect(safeHref("vbscript:x")).toBeNull();
    expect(safeHref("/relative")).toBeNull();
    expect(safeHref("")).toBeNull();
  });
});
