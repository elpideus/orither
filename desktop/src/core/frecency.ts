/** How much something was used, fading with time: one use counts half as much ten days later. */
export interface Use {
  score: number;
  at: number;
}

export type Uses = Record<string, Use>;

const HALF_LIFE = 10 * 24 * 3_600_000;
const KEPT = 120;

/** What a use is worth at `now`. */
export function worth(use: Use | undefined, now: number): number {
  return use ? use.score * 0.5 ** (Math.max(0, now - use.at) / HALF_LIFE) : 0;
}

/** `uses` with one more of `id`, and the ones that matter least dropped. */
export function counted(uses: Uses, id: string, now: number): Uses {
  const next = { ...uses, [id]: { score: worth(uses[id], now) + 1, at: now } };
  const ids = Object.keys(next);
  if (ids.length <= KEPT) return next;
  const last = ids.reduce((least, one) => (worth(next[one], now) < worth(next[least], now) ? one : least));
  delete next[last];
  return next;
}
