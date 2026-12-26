/** Colour arithmetic for core/palette.ts: whatever a desktop's colours are, text stays readable on them. */

export type Rgb = [number, number, number];

export function parse(color: string): Rgb | null {
  const match = /^#?([0-9a-f]{6})$/i.exec(color.trim());
  if (!match) return null;
  const value = parseInt(match[1], 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

export function hex(color: Rgb): string {
  return `#${color.map((part) => Math.round(part).toString(16).padStart(2, "0")).join("")}`;
}

/** Relative luminance, as WCAG defines it. */
export function luminance(color: Rgb): number {
  const [red, green, blue] = color.map((part) => {
    const c = part / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

/** How light a colour looks, from 0 to 100, in even steps (CIE L*). */
export function lightness(color: Rgb): number {
  const y = luminance(color);
  return y > 0.008856 ? 116 * Math.cbrt(y) - 16 : 903.3 * y;
}

/** From 1, the same, to 21, black on white. */
export function contrast(one: Rgb, other: Rgb): number {
  const [light, dark] = [luminance(one), luminance(other)].sort((a, b) => b - a);
  return (light + 0.05) / (dark + 0.05);
}

export function mix(from: Rgb, to: Rgb, share: number): Rgb {
  return from.map((part, index) => part + (to[index] - part) * share) as Rgb;
}

const STEPS = 25;

/** `color` in its own hue and strength, as light as `to` says from 0 to 1. */
function relit(color: Rgb, to: number): Rgb {
  const [least, , most] = [...color].sort((a, b) => a - b).map((part) => part / 255);
  const [from, spread] = [(least + most) / 2, most - least];
  if (spread === 0) return color.map(() => Math.round(to * 255)) as Rgb;
  const wider = (1 - Math.abs(2 * to - 1)) / (1 - Math.abs(2 * from - 1));
  return color.map((part) => Math.round((to + (part / 255 - from) * wider) * 255)) as Rgb;
}

/** `color`, made darker or lighter only as far as it takes to stand out from every one of `grounds`, and still that colour. */
export function standing(color: Rgb, darker: boolean, grounds: Rgb[], least: number): Rgb {
  const from = (Math.min(...color) + Math.max(...color)) / 510;
  const to = darker ? 0 : 1;
  for (let step = 0; step < STEPS * 2; step++) {
    const moved = step ? relit(color, from + ((to - from) * step) / (STEPS * 2)) : color;
    if (grounds.every((ground) => contrast(moved, ground) >= least)) return moved;
  }
  return darker ? [0, 0, 0] : [255, 255, 255];
}

/** `color`, moved toward `toward` only as far as it takes to stand out from every one of `grounds`. */
export function readable(color: Rgb, toward: Rgb, grounds: Rgb[], least: number): Rgb {
  for (let step = 0; step <= STEPS; step++) {
    // As it will be written, which is in whole numbers.
    const moved = mix(color, toward, step / STEPS).map(Math.round) as Rgb;
    if (grounds.every((ground) => contrast(moved, ground) >= least)) return moved;
  }
  return toward;
}
