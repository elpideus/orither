import type { LucideIcon } from "lucide-react";

export interface Point {
  x: number;
  y: number;
}

export interface Item {
  icon?: LucideIcon;
  label: string;
  run: () => void;
  /** The keys that do the same, as "Ctrl+C". */
  keys?: string;
  /** It takes something away for good. */
  danger?: boolean;
  disabled?: boolean;
  /** For one of several: whether it is the one. */
  checked?: boolean;
}

/** What a menu is made of. What does not apply is left out by writing `condition && item`. */
export type Entry = Item | "line" | "" | false | null | undefined;

/** The entries that are there, with no line at an end and no two together. */
export function tidy(entries: Entry[]): (Item | "line")[] {
  const kept: (Item | "line")[] = [];
  for (const entry of entries) if (entry && (entry !== "line" || (kept.length > 0 && kept.at(-1) !== "line"))) kept.push(entry);
  if (kept.at(-1) === "line") kept.pop();
  return kept;
}

type Box = Pick<DOMRect, "left" | "right" | "top" | "bottom">;
type Size = Pick<DOMRect, "width" | "height">;

/** How near something that floats comes to the window's edge, and to what opened it. */
const MARGIN = 8;
const GAP = 6;

export const boxOf = ({ x, y }: Point): Box => ({ left: x, right: x, top: y, bottom: y });

/**
 * Where a panel goes that opens from `from`: under it, or above it where there is more room, and from
 * its left or right edge, whichever keeps it in the window. `origin` is the corner it grows from.
 */
export function placed(from: Box, { width, height }: Size, room: Size, align: "start" | "end" = "start"): { left: number; top: number; origin: string } {
  const gap = from.top === from.bottom ? 0 : GAP;
  const below = room.height - from.bottom - gap - MARGIN;
  const above = height > below && from.top > room.height - from.bottom;
  const [start, end] = [from.left, from.right - width];
  const atEnd = align === "end" ? end >= MARGIN : start + width > room.width - MARGIN && end >= MARGIN;
  const inside = (at: number, size: number, all: number) => Math.max(MARGIN, Math.min(at, all - MARGIN - size));
  return {
    left: inside(atEnd ? end : start, width, room.width),
    top: inside(above ? from.top - gap - height : from.bottom + gap, height, room.height),
    origin: `${above ? "bottom" : "top"} ${atEnd ? "right" : "left"}`,
  };
}

/** The entry a typed letter leads to: the next one after `at` that begins with it, round to the first. */
export function byLetter(labels: string[], at: number, letter: string): number {
  const wanted = letter.toLocaleLowerCase();
  for (let step = 1; step <= labels.length; step++) {
    const next = (at + step + labels.length) % labels.length;
    if (labels[next].trim().toLocaleLowerCase().startsWith(wanted)) return next;
  }
  return -1;
}
