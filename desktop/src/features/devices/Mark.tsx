import type { CSSProperties } from "react";

import { markFor } from "./brands";

interface Drawing {
  box: string;
  path: string;
  /** How many times as wide as high. */
  ratio: number;
}

// Simple Icons, each cut to its own edges. See NOTICE.
const files = import.meta.glob<string>("./marks/*.svg", { query: "?raw", import: "default", eager: true });

const drawings = new Map<string, Drawing>(
  Object.entries(files).map(([file, svg]) => {
    const box = /viewBox="([^"]+)"/.exec(svg)![1];
    const [, , width, height] = box.split(" ").map(Number);
    return [/(\w+)\.svg$/.exec(file)![1], { box, path: / d="([^"]+)"/.exec(svg)![1], ratio: width / height }];
  }),
);

/** Lower than this a sign's own lines run together, and a word's letters do. */
const LEAST = { sign: 11, word: 6 };
const WORD = 2.4;

/**
 * How large a brand's mark is in a square of `size`, so that a word looks as large as a sign beside
 * it. Nothing where that is too small to read.
 */
function fit(ratio: number, size: number, most: number): { width: number; height: number } | null {
  const width = Math.min(size * Math.sqrt(ratio), most);
  const height = width / ratio;
  return height < (ratio > WORD ? LEAST.word : LEAST.sign) ? null : { width, height };
}

export function markDrawing(whose: { brand: string; maker: string }, size: number, most = Infinity) {
  const brand = markFor(whose);
  const drawing = brand?.mark ? drawings.get(brand.mark) : undefined;
  const fits = drawing && fit(drawing.ratio, size, most);
  return fits ? { ...drawing, ...fits, name: brand!.name } : null;
}

/** The mark of a phone's brand, or nothing for one that has none or has no room. */
export function BrandMark({ brand, maker = "", size, most, style }: { brand: string; maker?: string; size: number; /** The widest a word may be. */ most?: number; style?: CSSProperties }) {
  const mark = markDrawing({ brand, maker }, size, most);
  if (!mark) return null;
  return (
    <svg className="brand-mark" width={mark.width} height={mark.height} viewBox={mark.box} style={style} role="img" aria-label={mark.name}>
      <path d={mark.path} />
    </svg>
  );
}
