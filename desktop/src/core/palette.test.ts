import assert from "node:assert/strict";
import { test } from "node:test";

import schemes from "../dev/schemes.json" with { type: "json" };
import { contrast, lightness, parse, type Rgb } from "./colors.ts";
import { DARK, derive, isLight, LIGHT, type Theme } from "./palette.ts";

const all: Record<string, Theme> = { dark: DARK, light: LIGHT, ...schemes };
const colors = (theme: Theme) => {
  const derived = derive(theme);
  return (name: string) => parse(derived[`--${name}`]) as Rgb;
};

test("Orither's own colours are the ones it is designed with", () => {
  const { "--bg": bg, "--surface": island, "--group": card, "--surface-2": control, "--hover": hover, "--line": line } = derive(DARK);
  assert.deepEqual([bg, island, card, control, hover, line], ["#171717", "#1c1c1c", "#202020", "#252525", "#2c2c2c", "#2e2e2e"]);
  const light = derive(LIGHT);
  assert.deepEqual([light["--bg"], light["--surface"], light["--group"], light["--surface-2"], light["--hover"], light["--line"]], ["#f3f3f3", "#f9f9f9", "#fdfdfd", "#ffffff", "#ededed", "#dcdcdc"]);
  assert.equal(light["--accent-ink"], LIGHT.accent);
});

test("a desktop with the same greys changes only the accent", () => {
  const own = derive(DARK);
  const theirs = derive(schemes["grey-pink"]);
  const changed = Object.keys(own).filter((name) => own[name] !== theirs[name]);
  assert.deepEqual(changed, ["--accent", "--accent-contrast", "--accent-ink"]);
});

for (const [name, theme] of Object.entries(all)) {
  test(`${name}: each layer is lighter than the one it lies on, and all of it can be read`, () => {
    const of = colors(theme);
    const layers = ["bg", "surface", "group", "surface-2"].map(of);
    layers.reduce((under, over) => (assert.ok(lightness(over) > lightness(under)), over));
    assert.ok(isLight(theme) ? lightness(of("hover")) < lightness(of("bg")) : lightness(of("hover")) > lightness(of("surface-2")));
    for (const ground of [...layers, of("hover")]) {
      for (const words of ["text", "text-dim", "accent-ink", "danger"]) assert.ok(contrast(of(words), ground) >= 4.5, words);
    }
    for (const ground of layers) assert.ok(contrast(of("edge"), ground) >= 3);
    assert.ok(contrast(of("accent-contrast"), of("accent")) >= 4.5);
    // The knob of a switch that is on, and the tick in a drawing, are in the window's colour.
    assert.ok(contrast(of("bg"), of("accent-ink")) >= 4.5);
  });
}

test("a scheme that keeps its order keeps its colours", () => {
  const { "--bg": bg, "--surface": island, "--surface-2": control } = derive(schemes["breeze-dark"]);
  assert.equal(bg, schemes["breeze-dark"].window);
  // Breeze Dark's view is darker than its window, so the island is made from the window.
  assert.notEqual(island, schemes["breeze-dark"].view);
  assert.equal(control, schemes["breeze-dark"].button);
});

test("an accent that is hard to read gets darker or lighter, never greyer", () => {
  const pink = derive({ ...schemes["breeze-light"], accent: schemes["grey-pink"].accent })["--accent-ink"];
  const [red, green, blue] = parse(pink) as Rgb;
  assert.ok(red > blue && blue > green && red - green >= 0x41, pink);
  assert.equal(derive({ ...LIGHT, accent: "#808080" })["--accent-ink"].slice(1).match(/../g)?.every((part, _, all) => part === all[0]), true);
});

test("colours that cannot be read as colours fall back on Orither's own", () => {
  assert.deepEqual(derive({ ...schemes["grey-pink"], view: "oops" }), derive(DARK));
});
