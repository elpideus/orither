import assert from "node:assert/strict";
import { test } from "node:test";

import { contrast, hex, parse, readable, type Rgb } from "./colors.ts";

const color = (text: string) => parse(text) as Rgb;

test("reads and writes a colour", () => {
  assert.deepEqual(parse("#3daee9"), [61, 174, 233]);
  assert.equal(hex([61, 174, 233]), "#3daee9");
  assert.equal(parse("rgb(1, 2, 3)"), null);
});

test("measures contrast as WCAG does", () => {
  assert.equal(contrast(color("#000000"), color("#ffffff")), 21);
  assert.equal(contrast(color("#777777"), color("#777777")), 1);
});

test("leaves a colour that is readable already alone", () => {
  assert.equal(hex(readable(color("#5b5e66"), color("#1c1d20"), [color("#ffffff")], 4.5)), "#5b5e66");
});

test("moves Breeze's dim text and accent until they can be read", () => {
  const grounds = [color("#eff0f1"), color("#fcfcfc")];
  for (const faint of ["#707d8a", "#3daee9", "#f7e463"]) {
    const moved = readable(color(faint), color("#232627"), grounds, 4.5);
    assert.ok(grounds.every((ground) => contrast(moved, ground) >= 4.5), faint);
  }
});

test("a switch's knob, in the window's colour, shows on every accent", () => {
  for (const [window, hover, text] of [["#f3f3f3", "#ededed", "#1b1b1b"], ["#171717", "#2c2c2c", "#ebebeb"], ["#202326", "#36383b", "#fcfcfc"]].map((theme) => theme.map(color))) {
    for (let hue = 0; hue < 360; hue += 15) {
      for (const light of [0.15, 0.5, 0.9]) {
        const channel = (offset: number) => 255 * (light - Math.min(light, 1 - light) * Math.max(-1, Math.min(((offset + hue / 30) % 12) - 3, 9 - ((offset + hue / 30) % 12), 1)));
        const track = readable([channel(0), channel(8), channel(4)], text, [window, hover], 4.5);
        assert.ok(contrast(track, window) >= 4.5, `hue ${hue}, light ${light}`);
      }
    }
  }
});
