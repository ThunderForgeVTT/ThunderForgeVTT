/**
 * Spec 113 (research R8): where each entry sits in the lore graph.
 *
 * A small force layout, deterministic so the same lore draws the same
 * picture every time: starting places come from each entry's id, the
 * number of steps is fixed, and nothing reads the clock or `Math.random`.
 * Linked entries pull together, every pair pushes apart, and a weak pull to
 * the middle keeps unlinked entries on the page.
 */

export type GraphPoint = { id: string; x: number; y: number };

export type LayoutOptions = {
  width: number;
  height: number;
  iterations?: number;
};

/** A 32-bit FNV-1a hash of `text`: the seed for an entry's first place. */
export function hashId(text: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

/** A point on a circle, chosen by `id`, around the middle of the page. */
function seeded(id: string, width: number, height: number) {
  const h = hashId(id);
  const angle = ((h & 0xffff) / 0x10000) * Math.PI * 2;
  const radius =
    (0.15 + ((h >>> 16) / 0x10000) * 0.3) * Math.min(width, height);
  return {
    x: width / 2 + Math.cos(angle) * radius,
    y: height / 2 + Math.sin(angle) * radius,
  };
}

/**
 * Positions for `ids`, joined by `edges` ([source, target] pairs naming ids
 * in `ids`; others are ignored). The same input always gives the same
 * output.
 */
export function layoutGraph(
  ids: readonly string[],
  edges: readonly (readonly [string, string])[],
  { width, height, iterations = 200 }: LayoutOptions,
): GraphPoint[] {
  const n = ids.length;
  if (n === 0) return [];
  const sorted = [...ids].sort();
  const index = new Map(sorted.map((id, i) => [id, i]));
  const xs = new Float64Array(n);
  const ys = new Float64Array(n);
  sorted.forEach((id, i) => {
    const p = seeded(id, width, height);
    xs[i] = p.x;
    ys[i] = p.y;
  });
  const links: [number, number][] = [];
  for (const [a, b] of edges) {
    const i = index.get(a);
    const j = index.get(b);
    if (i !== undefined && j !== undefined && i !== j) {
      links.push(i < j ? [i, j] : [j, i]);
    }
  }
  // In one order whatever order they came in: sums in floating point
  // depend on it.
  links.sort((p, q) => p[0] - q[0] || p[1] - q[1]);
  const area = width * height;
  const k = Math.sqrt(area / n);
  const dx = new Float64Array(n);
  const dy = new Float64Array(n);
  let temperature = Math.min(width, height) / 8;
  const cooling = temperature / (iterations + 1);
  for (let step = 0; step < iterations; step += 1) {
    dx.fill(0);
    dy.fill(0);
    // Every pair pushes apart.
    for (let i = 0; i < n; i += 1) {
      for (let j = i + 1; j < n; j += 1) {
        let ddx = xs[i] - xs[j];
        let ddy = ys[i] - ys[j];
        let d2 = ddx * ddx + ddy * ddy;
        if (d2 < 0.01) {
          // Two at one place: part them along a fixed direction.
          ddx = ((i - j) % 7) + 0.5;
          ddy = ((j - i) % 5) + 0.5;
          d2 = ddx * ddx + ddy * ddy;
        }
        const force = (k * k) / d2;
        dx[i] += ddx * force;
        dy[i] += ddy * force;
        dx[j] -= ddx * force;
        dy[j] -= ddy * force;
      }
    }
    // Linked ones pull together.
    for (const [i, j] of links) {
      const ddx = xs[i] - xs[j];
      const ddy = ys[i] - ys[j];
      const d = Math.sqrt(ddx * ddx + ddy * ddy) || 0.01;
      const force = d / k;
      dx[i] -= ddx * force;
      dy[i] -= ddy * force;
      dx[j] += ddx * force;
      dy[j] += ddy * force;
    }
    // Everything drifts a little toward the middle, and moves no further
    // than the temperature allows.
    for (let i = 0; i < n; i += 1) {
      dx[i] += (width / 2 - xs[i]) * 0.02;
      dy[i] += (height / 2 - ys[i]) * 0.02;
      const d = Math.sqrt(dx[i] * dx[i] + dy[i] * dy[i]) || 1;
      const move = Math.min(d, temperature);
      xs[i] += (dx[i] / d) * move;
      ys[i] += (dy[i] / d) * move;
      xs[i] = Math.min(width - 20, Math.max(20, xs[i]));
      ys[i] = Math.min(height - 20, Math.max(20, ys[i]));
    }
    temperature -= cooling;
  }
  const at = new Map(sorted.map((id, i) => [id, i]));
  return ids.map((id) => {
    const i = at.get(id) ?? 0;
    return {
      id,
      x: Math.round(xs[i] * 100) / 100,
      y: Math.round(ys[i] * 100) / 100,
    };
  });
}
