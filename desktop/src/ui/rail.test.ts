import assert from "node:assert/strict";
import { test } from "node:test";

import { BUMP, EDGE, FRONT, liftOf, markOf, NARROW, narrowness, outline, REAR, Weight, WIDE, type Look } from "./rail.ts";

const narrow: Look = { width: NARROW, height: 600, from: 120, to: 120, shown: 1 };
const wide: Look = { ...narrow, width: WIDE };

/** How far right a path goes. */
const reach = (path: string) => Math.max(...[...path.matchAll(/C[^A-Z]*/g)].flatMap(([part]) => part.slice(1).split(" ").filter((_, index) => index % 2 === 0).map(Number)), 0);

test("the edge rises over the page only without names, and lower the longer the way", () => {
  assert.equal(reach(outline(narrow)), NARROW - 0.5 + BUMP);
  assert.equal(reach(outline(wide)), 0);
  assert.ok(reach(outline({ ...narrow, to: 220 })) < NARROW + BUMP / 1.5);
  assert.equal(reach(outline({ ...narrow, shown: 0 })), 0);
});

test("the mark is a bar beside a name and a disc in the bump", () => {
  const bar = markOf(wide);
  assert.deepEqual([bar.x, bar.width, bar.height, bar.y], [7, 3, 16, 112]);
  const disc = markOf(narrow);
  assert.equal(disc.width, disc.height);
  assert.ok(disc.x + disc.width < NARROW + BUMP);
  const moving = markOf({ ...narrow, to: 220 });
  assert.ok(moving.height > disc.height && moving.width < disc.width);
});

test("the icon of the page is in the middle of its disc, and the ones beside it stay", () => {
  const disc = markOf(narrow);
  assert.equal(25.5 + liftOf(narrow, 120, 37), disc.x + disc.width / 2);
  assert.equal(liftOf(narrow, 157, 37), 0);
  assert.equal(liftOf(wide, 120, 37), 0);
});

test("a spring is there to the eye in half a second at most, and the front before the rear", () => {
  const frames = (pull: typeof FRONT) => {
    const weight = new Weight(0);
    let there = 0;
    for (let frame = 1; frame < 200; frame++) {
      weight.pull(pull, 300, 1 / 60);
      if (Math.abs(weight.at - 300) > 2) there = frame + 1;
    }
    return there;
  };
  assert.ok(frames(FRONT) < frames(REAR));
  assert.ok(frames(REAR) <= 30, String(frames(REAR)));
  assert.ok(frames(EDGE) <= 20, String(frames(EDGE)));
});

test("a hitch does not make it jump", () => {
  const weight = new Weight(0);
  weight.pull(EDGE, 100, 5);
  assert.ok(weight.at < 40);
});

test("half open is half of everything", () => assert.equal(narrowness((WIDE + NARROW) / 2), 0.5));
