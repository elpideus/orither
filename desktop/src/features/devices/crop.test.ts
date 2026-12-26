import assert from "node:assert/strict";
import { test } from "node:test";

import { held, laid, MOST, moved, squareOf, START, zoomed, type View } from "./crop.ts";

const photo = { width: 4000, height: 3000 };
const near = (one: number, two: number) => assert.ok(Math.abs(one - two) < 1e-9, `${one} is not ${two}`);

test("a picture starts with its middle, as large as fits", () => {
  const square = squareOf(START, photo);
  near(square.x, 0.125);
  near(square.y, 0);
  near(square.side, 1);
});

test("no part of the window is ever empty", () => {
  for (const picture of [photo, { width: 3000, height: 4000 }, { width: 5, height: 5 }, { width: 9000, height: 20 }])
    for (const view of [START, { x: -4, y: 9, zoom: 0.1 }, { x: 1, y: 1, zoom: 99 }, { x: 0, y: 1, zoom: 2.5 }]) {
      const at = laid(held(view, picture), picture);
      assert.ok(at.left <= 1e-9 && at.top <= 1e-9 && at.left + at.width >= 1 - 1e-9 && at.top + at.height >= 1 - 1e-9, JSON.stringify({ picture, view, at }));
    }
  near(held({ x: 0.5, y: 0.5, zoom: 99 }, photo).zoom, MOST);
});

test("a picture follows the hand", () => {
  const view: View = { x: 0.5, y: 0.5, zoom: 2 };
  const before = laid(view, photo);
  const after = laid(moved(view, photo, 0.1, -0.2), photo);
  near(after.left - before.left, 0.1);
  near(after.top - before.top, -0.2);
});

test("what is under the pointer stays there while the picture grows", () => {
  const at = { x: 0.2, y: -0.1 };
  const under = (view: View) => {
    const { left, top, width, height } = laid(view, photo);
    return [(0.5 + at.x - left) / width, (0.5 + at.y - top) / height];
  };
  const view: View = { x: 0.5, y: 0.5, zoom: 2 };
  const [before, after] = [under(view), under(zoomed(view, photo, 3, at))];
  near(before[0], after[0]);
  near(before[1], after[1]);
});
