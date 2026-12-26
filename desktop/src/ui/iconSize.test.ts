import assert from "node:assert/strict";
import { test } from "node:test";

import { scaleOf } from "./iconSize.ts";

const SIDE = 48;
const drawn = (inside: (x: number, y: number) => boolean) => {
  const pixels = new Uint8ClampedArray(SIDE * SIDE * 4);
  for (let y = 0; y < SIDE; y++) for (let x = 0; x < SIDE; x++) pixels[(y * SIDE + x) * 4 + 3] = inside(x + 0.5 - SIDE / 2, y + 0.5 - SIDE / 2) ? 255 : 10;
  return pixels;
};
const circle = (radius: number) => drawn((x, y) => Math.hypot(x, y) < radius);
const square = drawn(() => true);

test("a round icon with the usual room around it stays as it is", () => assert.equal(scaleOf(circle(21.9)), 1));

test("a square one takes as much room as a round one", () => {
  const side = SIDE * scaleOf(square);
  assert.ok(side > 38 && side < 40, String(side));
  assert.ok(Math.abs(side ** 2 - Math.PI * 22 ** 2) < 30);
});

test("what is open in the middle counts as covered, and a small one is not made larger", () => {
  assert.ok(scaleOf(drawn((x, y) => Math.max(Math.abs(x), Math.abs(y)) > 20)) < 0.85);
  assert.equal(scaleOf(circle(10)), 1);
  assert.equal(scaleOf(drawn(() => false)), 1);
});
