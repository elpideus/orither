// Where the lines of a phone's drawing go, at the size it is drawn at. Pure, so that tests can try any phone.

import type { Cut, Form, Screen } from "./look.ts";

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
  /** The radius of its corners. */
  r: number;
}

export interface Shape {
  body: Box;
  screen: Box;
  cut: (Box & { kind: Cut["kind"] }) | null;
  /** Where a foldable folds, from one end to the other. */
  fold: { x1: number; y1: number; x2: number; y2: number } | null;
  /** The keys at its side, where there is room to tell them. */
  keys: Box[];
}

/** From here on a drawing has its keys, and room between the screen and the edge. */
const LARGE = 44;

/** What is around the screen, in millimetres: at the sides, above and below. */
function rim({ width, height, cut }: Screen, form: Form): { side: number; top: number; bottom: number } {
  if (form === "tablet") return { side: 7, top: 7, bottom: 7 };
  if (form !== "phone") return { side: 2.4, top: 2.4, bottom: 2.4 };
  if (cut) return { side: 2, top: 2, bottom: cut.kind === "hole" || cut.kind === "pill" ? 2.4 : 4 };
  // With nothing in its screen a phone has its camera above it: in much room on an old one, in little on a tall one.
  return Math.max(width, height) / Math.min(width, height) < 1.9 ? { side: 2.6, top: 14, bottom: 14 } : { side: 2, top: 5.5, bottom: 5.5 };
}

/**
 * The drawing of a phone in a square of `size`. Every edge is on a whole pixel of the screen it is
 * shown on, `density` to each of the page's, so that it is as crisp at 20 as at 160.
 */
export function shapeOf(screen: Screen, form: Form, size: number, density = 1): Shape {
  const snap = (value: number) => Math.round(value * density) / density;
  const least = (value: number, pixels = 1) => Math.max(snap(value), pixels / density);
  /** Of the same parity as the square, so that it stands in its middle. */
  const centred = (value: number, room: number) => {
    const whole = Math.round(value * density);
    return Math.min(whole + ((whole + Math.round(room * density)) % 2), Math.round(room * density)) / density;
  };

  const [wide, high] = screen.mm ?? [screen.width / 16, screen.height / 16];
  const edge = rim(screen, form);
  const whole = { width: wide + 2 * edge.side, height: high + edge.top + edge.bottom };
  const large = size >= LARGE;
  // The keys stick out, and need their place.
  const room = large ? size - 2 / density : size;
  const scale = Math.min(size / whole.height, room / whole.width);
  const width = centred(whole.width * scale, size);
  const height = centred(whole.height * scale, size);
  const body = { x: (size - width) / 2, y: (size - height) / 2, width, height, r: 0 };

  const side = least(edge.side * scale);
  const top = least(edge.top * scale);
  const bottom = least(edge.bottom * scale);
  const inner: Box = { x: body.x + side, y: body.y + top, width: width - 2 * side, height: height - top - bottom, r: 0 };
  // The same corner in millimetres as on the phone, and a small one always: a phone is never quite square.
  const corner = (screen.corner / screen.width) * inner.width;
  inner.r = Math.min(corner, inner.width / 3);
  body.r = Math.min(Math.max((inner.r + side) * 1.12, size * 0.05), width / 2.4);

  const within = inner.width / screen.width;
  const fold =
    form === "flip"
      ? { x1: inner.x, y1: snap(inner.y + inner.height / 2), x2: inner.x + inner.width, y2: snap(inner.y + inner.height / 2) }
      : form === "fold"
        ? { x1: snap(size / 2), y1: inner.y, x2: snap(size / 2), y2: inner.y + inner.height }
        : null;
  return { body, screen: inner, cut: screen.cut && cutOf(screen.cut), fold, keys: large && form !== "tablet" ? keysOf() : [] };

  function cutOf(cut: Cut): Shape["cut"] {
    if (cut.kind === "hole" || cut.kind === "pill") {
      const d = Math.max(cut.height * within, 1.6);
      const w = cut.kind === "hole" ? d : Math.max(cut.width * within, 2.4 * d);
      const middle = inner.x + (cut.x + cut.width / 2) * within;
      const y = Math.max(cut.y * within, large ? 0 : 1 / density);
      // One in the middle stays there to the pixel.
      return { kind: cut.kind, x: middle - w / 2, y: inner.y + y, width: w, height: d, r: d / 2 };
    }
    const w = Math.max(cut.width * within, cut.kind === "drop" ? 2 : 4);
    const h = Math.max(cut.height * within, 1);
    return { kind: cut.kind, x: inner.x + (cut.x + cut.width / 2) * within - w / 2, y: inner.y, width: w, height: h, r: Math.min(h, w / 2) * 0.8 };
  }

  function keysOf(): Box[] {
    const x = body.x + width - 0.5 / density;
    const key = (from: number, to: number): Box => ({ x, y: snap(body.y + height * from), width: 1.5 / density, height: snap(height * (to - from)), r: 0.75 / density });
    return form === "fold" ? [key(0.2, 0.32), key(0.36, 0.43)] : [key(0.2, 0.31), key(0.35, 0.42)];
  }
}
