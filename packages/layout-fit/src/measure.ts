import type { Box, Measurement } from "./types.ts";

/**
 * Spec 104: the in-page half of the fit check. One `page.evaluate` walks the
 * rendered tree once and returns every visible element's geometry as plain
 * data; the rules in `rules.ts` judge it in node.
 *
 * Everything below runs in the browser, so it must stay self-contained: no
 * imports, no helpers from outside the function.
 *
 * The elements are kept on `window` until the next measurement, so a finding
 * can be turned into a selector (`describeElements`) and outlined for its
 * screenshot (`outlineElements`) without measuring again.
 */
export interface MeasureArgs {
  scope: string | null;
  ignore: string[];
}

export function measureInPage(args: MeasureArgs): Measurement {
  type Ctx = {
    parent: number;
    clip: Box | null;
    hiddenClip: Box | null;
    hiddenBy: number;
    clippedX: boolean;
    pinnedRoot: number;
    ignored: boolean;
  };
  const INTERACTIVE =
    'a[href], button, input:not([type="hidden"]), select, textarea, summary, ' +
    '[role="button"], [role="link"], [role="tab"], [role="menuitem"], ' +
    '[role="checkbox"], [role="radio"], [role="switch"], [role="option"], ' +
    '[role="combobox"], [role="slider"]';
  // A native select's options are drawn by the browser's own popup, not in
  // the page: their boxes say nothing about whether the page fits.
  const SKIP = new Set([
    "OPTION",
    "OPTGROUP",
    "SCRIPT",
    "STYLE",
    "TEMPLATE",
    "NOSCRIPT",
    "LINK",
    "META",
    "HEAD",
  ]);
  const scrollX = window.scrollX;
  const scrollY = window.scrollY;
  const vw = document.documentElement.clientWidth;
  const vh = window.innerHeight;

  const inter = (a: Box | null, b: Box): Box | null => {
    if (a === null) return b;
    const x = Math.max(a.x, b.x);
    const y = Math.max(a.y, b.y);
    const r = Math.min(a.x + a.width, b.x + b.width);
    const btm = Math.min(a.y + a.height, b.y + b.height);
    return r > x && btm > y ? { x, y, width: r - x, height: btm - y } : null;
  };
  const EMPTY: Box = { x: 0, y: 0, width: 0, height: 0 };

  const kept: Element[] = [];
  const elements: Measurement["elements"] = [];
  const isIgnored = (el: Element) =>
    args.ignore.some((selector) => el.matches(selector));

  const ownText = (el: Element) => {
    for (const node of el.childNodes) {
      if (node.nodeType === Node.TEXT_NODE && node.textContent?.trim()) {
        return node.textContent.trim();
      }
    }
    return null;
  };

  const visit = (el: Element, ctx: Ctx) => {
    if (SKIP.has(el.tagName)) return;
    if (el.getAttribute("aria-hidden") === "true" || el.hasAttribute("inert")) {
      return;
    }
    const style = getComputedStyle(el);
    if (style.display === "none") return;
    if (style.display === "contents") {
      for (const child of el.children) visit(child, ctx);
      return;
    }
    if (style.visibility === "hidden" || Number(style.opacity) === 0) return;
    // A closed `<details>` shows only its summary. Chrome still reports
    // boxes for the rest, stacked where the summary is, so measured they
    // would overlap whatever follows the panel.
    if (el.parentElement?.tagName === "DETAILS" && el.tagName !== "SUMMARY") {
      if (!(el.parentElement as HTMLDetailsElement).open) return;
    }
    const rect = el.getBoundingClientRect();
    // Visually hidden text (`sr-only`) is for screen readers; its 1px box
    // is not a layout.
    if (rect.width <= 2 && rect.height <= 2 && el.tagName !== "svg") {
      if (style.overflow !== "visible") return;
    }
    const box: Box = {
      x: rect.left + scrollX,
      y: rect.top + scrollY,
      width: rect.width,
      height: rect.height,
    };
    const pinned = style.position === "fixed" || style.position === "sticky";
    const ignored = ctx.ignored || isIgnored(el);
    const index = elements.length;
    // A fixed element leaves every ancestor's clipping behind.
    const fixed = style.position === "fixed";
    const ownClip = fixed ? null : ctx.clip;
    const vis = rect.width > 0 && rect.height > 0 ? inter(ownClip, box) : null;
    const interactive = el.matches(INTERACTIVE);
    const text = ownText(el);
    const parentEl = el.parentElement;
    const inlineLink =
      el.tagName === "A" &&
      style.display === "inline" &&
      parentEl !== null &&
      ownText(parentEl) !== null;

    let lines: Box[] | undefined;
    if (interactive && style.display.startsWith("inline")) {
      const rects = [...el.getClientRects()].filter(
        (r) => r.width > 0 && r.height > 0,
      );
      if (rects.length > 1) {
        lines = rects.map((r) => ({
          x: r.left + scrollX,
          y: r.top + scrollY,
          width: r.width,
          height: r.height,
        }));
      }
    }

    let textInfo: Measurement["elements"][number]["text"];
    if (text !== null) {
      const he = el as HTMLElement;
      const clampsLines =
        style.getPropertyValue("-webkit-line-clamp") !== "none" &&
        style.getPropertyValue("-webkit-line-clamp") !== "";
      const clips =
        style.textOverflow === "ellipsis" ||
        style.overflowX === "hidden" ||
        style.overflowX === "clip" ||
        clampsLines;
      const overflows =
        he.scrollWidth > he.clientWidth + 1 ||
        (clampsLines && he.scrollHeight > he.clientHeight + 1);
      const named = (node: Element | null) =>
        node !== null &&
        ((node.getAttribute("title") ?? "").trim() !== "" ||
          (node.getAttribute("aria-label") ?? "").trim() !== "");
      // A select's chosen value may be cut short in its trigger: the whole
      // of it is in the list the trigger opens.
      const full =
        named(el) ||
        named(el.closest("[title]")) ||
        named(el.closest(INTERACTIVE)) ||
        el.closest('[role="combobox"], select') !== null;
      textInfo = { clips, overflows, full };
    }

    // Scrolling sideways only because it scrolls down: with `overflow-y`
    // back to `visible`, an authored `overflow-x: visible` computes as
    // `visible` again, and an authored `auto` or `scroll` stays.
    let strayScrollX: number | undefined;
    const elRoot = el === document.body || el === document.documentElement;
    if (
      !elRoot &&
      el instanceof HTMLElement &&
      (style.overflowX === "auto" || style.overflowX === "scroll") &&
      el.scrollWidth > el.clientWidth + 1
    ) {
      const saved = el.style.overflowY;
      el.style.overflowY = "visible";
      const authored = getComputedStyle(el).overflowX;
      el.style.overflowY = saved;
      if (authored === "visible")
        strayScrollX = el.scrollWidth - el.clientWidth;
    }

    kept.push(el);
    elements.push({
      ...(strayScrollX !== undefined ? { strayScrollX } : {}),
      i: index,
      parent: ctx.parent,
      tag: el.tagName.toLowerCase(),
      box,
      vis,
      clippedX: fixed ? false : ctx.clippedX,
      hiddenClip: fixed ? null : ctx.hiddenClip,
      hiddenBy: fixed ? -1 : ctx.hiddenBy,
      pinnedRoot: ctx.pinnedRoot === -1 && pinned ? index : ctx.pinnedRoot,
      interactive,
      ...(lines ? { lines } : {}),
      inlineLink,
      ignored,
      ...(textInfo ? { text: textInfo } : {}),
    });

    // SVG internals are drawing, not layout.
    if (el.tagName.toLowerCase() === "svg") return;

    const isRoot = el === document.body || el === document.documentElement;
    const clipsX = !isRoot && style.overflowX !== "visible";
    const clipsY = !isRoot && style.overflowY !== "visible";
    const hidesX =
      !isRoot && (style.overflowX === "hidden" || style.overflowX === "clip");
    let clip = ownClip;
    if (clipsX || clipsY) {
      const own: Box = {
        x: clipsX ? box.x : -1e9,
        y: clipsY ? box.y : -1e9,
        width: clipsX ? box.width : 2e9,
        height: clipsY ? box.height : 2e9,
      };
      clip = inter(ownClip, own) ?? EMPTY;
    }
    // Content inside a scroll container is reached by scrolling it; what an
    // outer ancestor hides is the container's own edge, not its content.
    const scrollsX = style.overflowX === "auto" || style.overflowX === "scroll";
    let hiddenClip = fixed || (!isRoot && scrollsX) ? null : ctx.hiddenClip;
    let hiddenBy = fixed || (!isRoot && scrollsX) ? -1 : ctx.hiddenBy;
    if (hidesX) {
      hiddenBy = index;
      const own: Box = { x: box.x, y: -1e9, width: box.width, height: 2e9 };
      hiddenClip = inter(ctx.hiddenClip, own) ?? EMPTY;
    }
    const childCtx: Ctx = {
      parent: index,
      clip,
      hiddenClip,
      hiddenBy,
      clippedX: (fixed ? false : ctx.clippedX) || clipsX,
      pinnedRoot: ctx.pinnedRoot === -1 && pinned ? index : ctx.pinnedRoot,
      ignored,
    };
    for (const child of el.children) visit(child, childCtx);
  };

  const root = args.scope ? document.querySelector(args.scope) : document.body;
  if (root) {
    visit(root, {
      parent: -1,
      clip: null,
      hiddenClip: null,
      hiddenBy: -1,
      clippedX: false,
      pinnedRoot: -1,
      ignored: false,
    });
  }
  (window as unknown as { __layoutFit: Element[] }).__layoutFit = kept;

  const pageMaxRaw = getComputedStyle(document.documentElement)
    .getPropertyValue("--page-max")
    .trim();
  let pageMax: number | null = null;
  if (pageMaxRaw) {
    const probe = document.createElement("div");
    probe.style.width = pageMaxRaw;
    probe.style.position = "absolute";
    probe.style.visibility = "hidden";
    document.body.appendChild(probe);
    pageMax = probe.getBoundingClientRect().width;
    probe.remove();
  }
  const main = document.querySelector("main");
  const mainChildren = main
    ? [...main.children]
        .map((child) => kept.indexOf(child))
        .filter((at) => at !== -1)
    : [];

  return {
    viewport: { width: vw, height: vh },
    scrollWidth: document.scrollingElement?.scrollWidth ?? vw,
    elements,
    pageMax,
    mainChildren,
  };
}

/**
 * A selector for each kept element: the nearest `data-testid` or `id`
 * ancestor, then `tag:nth-of-type` steps down to the element. Stable as long
 * as the content is, which the suite's fixed data makes it.
 */
export function describeInPage(indices: number[]): string[] {
  const kept =
    (window as unknown as { __layoutFit?: Element[] }).__layoutFit ?? [];
  const anchor = (el: Element): string | null => {
    const testId = el.getAttribute("data-testid");
    if (
      testId &&
      document.querySelectorAll(`[data-testid="${CSS.escape(testId)}"]`)
        .length === 1
    ) {
      return `[data-testid="${testId}"]`;
    }
    if (
      el.id &&
      document.querySelectorAll(`#${CSS.escape(el.id)}`).length === 1
    ) {
      return `#${CSS.escape(el.id)}`;
    }
    return null;
  };
  const step = (el: Element) => {
    const tag = el.tagName.toLowerCase();
    const parent = el.parentElement;
    if (!parent) return tag;
    const same = [...parent.children].filter((c) => c.tagName === el.tagName);
    return same.length === 1
      ? tag
      : `${tag}:nth-of-type(${same.indexOf(el) + 1})`;
  };
  return indices.map((index) => {
    const el = kept[index];
    if (!el) return "(not measured)";
    const parts: string[] = [];
    for (let at: Element | null = el; at; at = at.parentElement) {
      const named = anchor(at);
      if (named) {
        parts.unshift(named);
        break;
      }
      if (at === document.body) {
        parts.unshift("body");
        break;
      }
      parts.unshift(step(at));
    }
    return parts.join(" > ");
  });
}

/** Outline the kept elements by index (empty list removes the outlines). */
export function outlineInPage(indices: number[]): void {
  const kept =
    (window as unknown as { __layoutFit?: Element[] }).__layoutFit ?? [];
  for (const el of document.querySelectorAll("[data-layout-fit-outline]")) {
    (el as HTMLElement).style.outline = "";
    el.removeAttribute("data-layout-fit-outline");
  }
  for (const index of indices) {
    const el = kept[index] as HTMLElement | undefined;
    if (!el) continue;
    el.setAttribute("data-layout-fit-outline", "");
    el.style.outline = "3px solid #ff00ff";
  }
}

/**
 * Which elements make the page wider than the viewport. Layout does not say
 * why a box is wide: a too-wide element stretches every auto-width ancestor
 * and, through a shared grid track, its siblings too, so "the outermost box
 * past the edge" is usually a victim. This asks the layout instead.
 *
 * Starting at `body`, it hides each child in turn. When exactly one child's
 * absence brings the page back inside the viewport, the cause is in that
 * child, and it descends. When several would (a row of links, each of which
 * frees enough room), the overflow is their sum and the cause is the element
 * holding them, which does not wrap or shrink. When none would on its own,
 * there are several causes: it descends into the one whose absence narrows
 * the page most, records it, hides it and looks again, up to five times.
 * Everything is restored.
 *
 * Returns indices into the kept elements (see `measureInPage`), each with
 * the page's width while that cause was still there.
 */
export function blameInPage(): { index: number; pageWidth: number }[] {
  const kept =
    (window as unknown as { __layoutFit?: Element[] }).__layoutFit ?? [];
  const html = document.documentElement;
  const vw = html.clientWidth;
  const saved = {
    html: html.style.overflowX,
    body: document.body.style.overflowX,
  };
  html.style.overflowX = "visible";
  document.body.style.overflowX = "visible";
  const width = () =>
    document.scrollingElement?.scrollWidth ?? html.scrollWidth;
  const hidden: HTMLElement[] = [];
  const hide = (el: HTMLElement) => {
    el.dataset.layoutFitDisplay = el.style.display;
    el.style.setProperty("display", "none", "important");
  };
  const show = (el: HTMLElement) => {
    el.style.display = el.dataset.layoutFitDisplay ?? "";
    delete el.dataset.layoutFitDisplay;
  };
  const causes: { index: number; pageWidth: number }[] = [];
  try {
    for (let round = 0; round < 5 && width() > vw + 1; round += 1) {
      const pageWidth = width();
      let at: Element = document.body;
      for (;;) {
        const before = width();
        const fixing: HTMLElement[] = [];
        let narrowest: { child: HTMLElement; width: number } | null = null;
        for (const child of at.children) {
          if (!(child instanceof HTMLElement) || child.tagName === "SCRIPT")
            continue;
          hide(child);
          const without = width();
          show(child);
          if (without <= vw + 1) fixing.push(child);
          if (
            without < before - 1 &&
            (!narrowest || without < narrowest.width)
          ) {
            narrowest = { child, width: without };
          }
        }
        if (fixing.length === 1) {
          at = fixing[0];
        } else if (fixing.length === 0 && narrowest) {
          at = narrowest.child;
        } else {
          break;
        }
      }
      if (at === document.body) break;
      const index = kept.indexOf(at);
      if (index !== -1) causes.push({ index, pageWidth });
      hide(at as HTMLElement);
      hidden.push(at as HTMLElement);
    }
  } finally {
    for (const el of hidden) show(el);
    html.style.overflowX = saved.html;
    document.body.style.overflowX = saved.body;
  }
  return causes;
}
