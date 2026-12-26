import assert from "node:assert/strict";
import { test } from "node:test";

import { inTurn, names } from "./turn.ts";

const [pixel, poco, galaxy] = ["Pixel 9", "POCO F7", "Galaxy A55"].map((name) => ({ peer: name, name }));

test("a phone that asks later waits, in whatever order the computer lists them", () => {
  assert.equal(inTurn([pixel]), pixel);
  assert.equal(inTurn([poco, pixel], pixel.peer), pixel);
  assert.equal(inTurn([poco, galaxy], pixel.peer), poco, "the first one is answered, or its question is over");
  assert.equal(inTurn([], pixel.peer), undefined);
});

test("the line names every phone that sees the screens", () => {
  assert.equal(names([pixel]), "Pixel 9");
  assert.equal(names([pixel, poco]), "Pixel 9 and POCO F7");
  assert.equal(names([pixel, poco, galaxy]), "Pixel 9, POCO F7 and Galaxy A55");
});
