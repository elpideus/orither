import assert from "node:assert/strict";
import { test } from "node:test";

import { laidOut, type Shape } from "./layout.ts";

const tiles: Shape = { least: 100, height: (width) => width, gap: 4, heading: 36, after: 16 };
const rows: Shape = { height: () => 36, gap: 0, heading: 0, after: 0 };

// Three across 320: 104 wide each. Seven in the first group, two in the second.
const layout = laidOut([7, 2], 320, tiles);

test("as many share a row as fit", () => {
  assert.deepEqual(layout.box(0), { x: 0, y: 36, width: 104, height: 104 });
  assert.deepEqual(layout.box(4), { x: 108, y: 144, width: 104, height: 104 });
  assert.equal(layout.sections[1].top, 36 + 3 * 108 - 4 + 16);
  assert.deepEqual(layout.box(7), { x: 0, y: layout.sections[1].top + 36, width: 104, height: 104 });
  assert.equal(laidOut([5], 40, tiles).box(1).x, 0, "a window narrower than one still has one to a row");
});

test("what is in view is whole rows", () => {
  assert.deepEqual(layout.between(0, 100), [0, 3]);
  assert.deepEqual(layout.between(141, 143), [0, 0], "between two rows is nothing");
  assert.deepEqual(layout.between(150, layout.height), [3, 9]);
  assert.deepEqual(laidOut([10_000], 600, rows).between(3_600, 3_960), [99, 111]);
  assert.deepEqual(laidOut([], 600, rows).between(0, 900), [0, 0]);
});

test("a rectangle touches what it covers a part of", () => {
  assert.deepEqual(layout.touched({ x: 100, y: 130, width: 20, height: 20 }), [0, 1, 3, 4]);
  assert.deepEqual(layout.touched({ x: 105, y: 40, width: 1, height: 50 }), [], "in the gap");
  assert.deepEqual(layout.touched({ x: 0, y: 260, width: 320, height: 300 }), [6, 7, 8], "over two groups, and not where there is none");
  assert.deepEqual(layout.touched({ x: -50, y: -50, width: 20, height: 900 }), []);
});

test("the arrows keep the column, also over the end of a group", () => {
  assert.equal(layout.moved(1, "ArrowDown", 500), 4);
  assert.equal(layout.moved(4, "ArrowDown", 500), 6, "a short last row");
  assert.equal(layout.moved(6, "ArrowDown", 500), 7);
  assert.equal(layout.moved(8, "ArrowUp", 500), 6);
  assert.equal(layout.moved(0, "ArrowUp", 500), 0);
  assert.equal(layout.moved(8, "ArrowRight", 500), 8);
  assert.equal(layout.moved(3, "ArrowLeft", 500), 2);
  assert.equal(layout.moved(3, "End", 500), 8);
});

test("a page is what is in view, and at least one row", () => {
  const list = laidOut([100], 600, rows);
  assert.equal(list.moved(0, "PageDown", 360), 9);
  assert.equal(list.moved(9, "PageUp", 360), 0);
  assert.equal(list.moved(98, "PageDown", 360), 99);
  assert.equal(list.moved(5, "PageDown", 10), 6);
});
