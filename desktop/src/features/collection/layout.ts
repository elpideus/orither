/** Where everything of a long list is, worked out without the page, so that only what is in view need be there. */

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** What the things of a list look like. */
export interface Shape {
  /** The least one is wide. As many as fit share a row. Without it there is one to a row. */
  least?: number;
  /** How high one is that is this wide. */
  height: (width: number) => number;
  gap: number;
  /** The room for a group's name, and what is left free under a group. */
  heading: number;
  after: number;
}

export interface Section {
  /** The first of the list that is in it, and how many are. */
  first: number;
  count: number;
  top: number;
  height: number;
}

export interface Layout {
  sections: Section[];
  height: number;
  /** Where one is. */
  box: (index: number) => Box;
  /** Which rows are between two heights: the first in them, and the one after the last. */
  between: (top: number, bottom: number) => [from: number, to: number];
  /** All that a rectangle touches. */
  touched: (area: Box) => number[];
  /** Where a key leads to from one. `page` is how much is in view. */
  moved: (index: number, key: string, page: number) => number;
}

export const MOVES = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"]);

const clamp = (value: number, least: number, most: number) => Math.max(least, Math.min(most, value));

/** Lays out groups of so many things each over `width`. */
export function laidOut(groups: number[], width: number, { least, height, gap, heading, after }: Shape): Layout {
  const across = least ? Math.max(1, Math.floor((width + gap) / (least + gap))) : 1;
  const wide = Math.max(1, Math.floor((width - gap * (across - 1)) / across));
  const [column, row] = [wide + gap, height(wide) + gap];
  const high = row - gap;

  const sections: Section[] = [];
  let [first, top] = [0, 0];
  for (const count of groups) {
    const tall = heading + Math.ceil(count / across) * row - gap + after;
    sections.push({ first, count, top, height: tall });
    [first, top] = [first + count, top + tall];
  }
  const [all, tall] = [first, top];

  const sectionOf = (index: number) => {
    let [low, high] = [0, sections.length - 1];
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (sections[middle].first <= index) low = middle;
      else high = middle - 1;
    }
    return low;
  };
  const rowsOf = ({ count }: Section) => Math.ceil(count / across);

  const box = (index: number): Box => {
    const { first, top } = sections[sectionOf(index)];
    const at = index - first;
    return { x: (at % across) * column, y: top + heading + Math.floor(at / across) * row, width: wide, height: high };
  };

  /** The rows of a section between two heights: the first, and the one after the last. */
  const rows = (section: Section, from: number, to: number) => {
    const start = section.top + heading;
    return [Math.max(0, Math.ceil((from - start - high) / row)), Math.min(rowsOf(section), Math.floor((to - start) / row) + 1)];
  };

  const between = (from: number, to: number): [number, number] => {
    let [start, end] = [all, 0];
    for (const section of sections) {
      if (section.top > to) break;
      const [low, high] = rows(section, from, to);
      if (low >= high) continue;
      start = Math.min(start, section.first + low * across);
      end = section.first + Math.min(section.count, high * across);
    }
    return start < end ? [start, end] : [0, 0];
  };

  const touched = ({ x, y, width, height }: Box) => {
    const from = Math.max(0, Math.ceil((x - wide) / column));
    const to = Math.min(across, Math.floor((x + width) / column) + 1);
    const found: number[] = [];
    for (const section of sections) {
      if (section.top > y + height) break;
      const [low, high] = rows(section, y, y + height);
      for (let row = low; row < high; row++) {
        for (let at = from; at < to; at++) if (row * across + at < section.count) found.push(section.first + row * across + at);
      }
    }
    return found;
  };

  /** One row up or down, in the same column if there is one there. */
  const rowFrom = (index: number, by: 1 | -1) => {
    const at = sectionOf(index);
    const { first, count } = sections[at];
    const [line, place] = [Math.floor((index - first) / across) + by, (index - first) % across];
    if (line >= 0 && line < rowsOf(sections[at])) return first + Math.min(line * across + place, count - 1);
    const next = sections[at + by];
    if (!next) return index;
    return next.first + Math.min((by > 0 ? 0 : rowsOf(next) - 1) * across + place, next.count - 1);
  };

  const moved = (index: number, key: string, page: number) => {
    if (key === "Home") return 0;
    if (key === "End") return all - 1;
    if (key === "ArrowLeft" || key === "ArrowRight") return clamp(index + (key === "ArrowLeft" ? -1 : 1), 0, all - 1);
    const by = key === "ArrowUp" || key === "PageUp" ? -1 : 1;
    if (key.startsWith("Arrow")) return rowFrom(index, by);
    const start = box(index).y;
    let at = index;
    for (let next = rowFrom(at, by); next !== at && Math.abs(box(next).y - start) < page; next = rowFrom(at, by)) at = next;
    return at === index ? rowFrom(index, by) : at;
  };

  return { sections, height: tall, box, between, touched, moved };
}
