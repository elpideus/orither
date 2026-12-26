/** The layers of the window, made from what a desktop says of its colours. Pure, so that tests can try any scheme. */

import { contrast, hex, lightness, luminance, mix, parse, readable, standing, type Rgb } from "./colors.ts";

/** What a desktop says. `theme.rs` reads it. */
export interface Theme {
  window: string;
  view: string;
  /** Between the view and a button, where the desktop has one. */
  card: string | null;
  button: string;
  text: string;
  dim: string;
  accent: string;
  on_accent: string;
}

/** Orither's own colours, for a desktop that reports none. `theme.rs` and `ui/app.css` have the same. */
export const DARK: Theme = { window: "#171717", view: "#1c1c1c", card: "#202020", button: "#252525", text: "#ebebeb", dim: "#a0a0a0", accent: "#3ddc84", on_accent: "#062012" };
export const LIGHT: Theme = { window: "#f3f3f3", view: "#f9f9f9", card: "#fdfdfd", button: "#ffffff", text: "#1b1b1b", dim: "#5c5c5c", accent: "#136f3d", on_accent: "#ffffff" };

const TEXT_CONTRAST = 4.5;
const EDGE_CONTRAST = 3;
/** Text this far from its window is a high-contrast scheme, where the edges have to be seen too. */
const HIGH_CONTRAST = 19;
const DANGER: Record<"light" | "dark", Rgb> = { light: [0xc4, 0x28, 0x2d], dark: [0xef, 0x6b, 0x6f] };
const BLACK: Rgb = [0x14, 0x14, 0x14];
const WHITE: Rgb = [255, 255, 255];

/** The lightest a light window and its columns may be, so that what lies on them can still be lighter. */
const WINDOW_ROOM = 97;
const VIEW_ROOM = 98.6;

export const isLight = ({ window, text }: Pick<Theme, "window" | "text">): boolean => {
  const [ground, words] = [parse(window), parse(text)];
  return ground !== null && words !== null && luminance(ground) > luminance(words);
};

/** `color`, moved toward `toward` until it is `step` lighter than `under`. */
function above(under: Rgb, color: Rgb, toward: Rgb, step: number): Rgb {
  for (let share = 0; share < 1; share += 0.01) {
    const moved = mix(color, toward, share);
    if (lightness(moved) >= lightness(under) + step) return moved;
  }
  return toward;
}

interface Layers {
  bg: Rgb;
  island: Rgb;
  card: Rgb;
  control: Rgb;
  hover: Rgb;
}

/**
 * Background, island, card, control: each lighter than the one it lies on, in the dark and in the
 * light. The window's colour is kept, and one of the others that breaks the order, as Breeze Dark's
 * view does, is made from it.
 */
function layers(window: Rgb, view: Rgb, between: Rgb | null, button: Rgb, text: Rgb, light: boolean): Layers {
  const over = (color: Rgb, under: Rgb, step: number) => lightness(color) >= lightness(under) + step;
  if (light) {
    let bg = window;
    for (let share = 0; lightness(bg) > WINDOW_ROOM; share += 0.005) bg = mix(window, [0, 0, 0], share);
    const island = over(view, bg, 1) && lightness(view) <= VIEW_ROOM ? view : mix(bg, WHITE, 0.5);
    const control = over(button, island, 1) ? button : WHITE;
    const card = between && over(between, island, 0.4) && over(control, between, 0.4) ? between : mix(island, control, 0.667);
    return { bg, island, card, control, hover: mix(bg, text, 0.028) };
  }
  const island = over(view, window, 1) ? view : above(window, mix(window, text, 0.024), text, 2);
  const control = over(button, island, 1.6) ? button : above(island, mix(window, text, 0.066), text, 4);
  const card = between && over(between, island, 0.8) && over(control, between, 0.8) ? between : mix(island, control, 0.444);
  return { bg: window, island, card, control, hover: above(control, mix(window, text, 0.099), text, 2) };
}

/** The variables `ui/app.css` draws with. Words and the edges of controls are made readable on every layer. */
export function derive(theme: Theme): Record<string, string> {
  const given = [theme.window, theme.view, theme.button, theme.text, theme.dim, theme.accent, theme.on_accent].map(parse);
  if (given.some((color) => color === null)) return derive(isLight(theme) ? LIGHT : DARK);
  const [window, view, button, words, dim, accent, onAccent] = given as Rgb[];
  const light = isLight(theme);
  const { bg, island, card, control, hover } = layers(window, view, theme.card ? parse(theme.card) : null, button, words, light);
  const grounds = [bg, island, card, control, hover];
  const text = readable(words, light ? [0, 0, 0] : WHITE, grounds, TEXT_CONTRAST);
  const edge = readable(mix(island, text, 0.3), text, [bg, island, card, control], EDGE_CONTRAST);
  const line = light ? mix(bg, text, 0.1075) : above(control, mix(bg, text, 0.1075), text, 3);
  const better = contrast(BLACK, accent) > contrast(WHITE, accent) ? BLACK : WHITE;
  const colors: Record<string, Rgb> = {
    "--bg": bg,
    "--surface": island,
    "--group": card,
    "--surface-2": control,
    "--raised": control,
    "--hover": hover,
    "--line": contrast(text, bg) >= HIGH_CONTRAST ? edge : line,
    "--edge": edge,
    "--text": text,
    "--text-dim": readable(dim, text, grounds, TEXT_CONTRAST),
    "--accent": accent,
    "--accent-contrast": contrast(onAccent, accent) >= TEXT_CONTRAST ? onAccent : better,
    "--accent-ink": standing(accent, light, [...grounds, mix(card, accent, 0.16)], TEXT_CONTRAST),
    "--danger": readable(DANGER[light ? "light" : "dark"], text, grounds, TEXT_CONTRAST),
  };
  return Object.fromEntries(Object.entries(colors).map(([name, color]) => [name, hex(color)]));
}
