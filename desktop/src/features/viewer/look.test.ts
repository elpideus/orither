import assert from "node:assert/strict";
import { test } from "node:test";

import { asIn, closest, factorOf, fitted, isNotch, kept, WHOLE, zoomed } from "./look.ts";

const room = { width: 1000, height: 600 };

test("a picture is as large as fits, turned or not, and never blown up", () => {
  assert.deepEqual(fitted({ width: 4000, height: 3000 }, room), { width: 800, height: 600 });
  // Turned by a quarter it stands: 600 high is its width of 600.
  assert.deepEqual(fitted({ width: 4000, height: 3000 }, room, 1), { width: 600, height: 450 });
  assert.deepEqual(fitted({ width: 4000, height: 3000 }, room, -1), { width: 600, height: 450 });
  assert.deepEqual(fitted({ width: 48, height: 48 }, room), { width: 48, height: 48 });
});

test("what is under the pointer stays there", () => {
  const at = { x: 200, y: -100 };
  const near = zoomed(WHOLE, 2, at, 8);
  assert.deepEqual(near, { scale: 2, x: -200, y: 100, turns: 0 });
  // The same point of the picture is under the pointer before and after.
  assert.equal((at.x - near.x) / near.scale, at.x);
  assert.deepEqual(zoomed(near, 0.5, at, 8), { ...WHOLE });
});

test("one goes no farther out than all of it, and no closer than its dots", () => {
  assert.equal(zoomed(WHOLE, 0.2, { x: 0, y: 0 }, 8).scale, 1);
  assert.equal(zoomed(WHOLE, 99, { x: 0, y: 0 }, 8).scale, 8);
  assert.equal(closest({ width: 4000, height: 3000 }, { width: 800, height: 600 }), 40);
  assert.equal(closest({ width: 20, height: 20 }, { width: 20, height: 20 }), 8);
});

test("no more empty room beside it than there has to be", () => {
  const fit = { width: 800, height: 600 };
  assert.deepEqual(kept({ scale: 1, x: 50, y: 50, turns: 0 }, fit, room), { scale: 1, x: 0, y: 0, turns: 0 });
  assert.deepEqual(kept({ scale: 2, x: 900, y: -900, turns: 0 }, fit, room), { scale: 2, x: 300, y: -300, turns: 0 });
  // Turned, its height is what is wide.
  assert.deepEqual(kept({ scale: 2, x: 900, y: -900, turns: 1 }, fit, room), { scale: 2, x: 100, y: -500, turns: 1 });
});

test("it grows out of its tile, cut to the tile's shape", () => {
  const tile = { left: 100, top: 100, width: 100, height: 100 };
  const place = { left: 0, top: 0, width: 800, height: 400 };
  assert.deepEqual(asIn(tile, place, 4), { transform: "translate(-250px, -50px) scale(0.25)", clipPath: "inset(0px 200px round 16px)" });
});

test("a wheel is told from a trackpad", () => {
  assert.ok(isNotch({ deltaX: 0, deltaY: 120, ctrlKey: false }));
  assert.ok(!isNotch({ deltaX: 0, deltaY: 3.5, ctrlKey: false }));
  assert.ok(!isNotch({ deltaX: 40, deltaY: 100, ctrlKey: false }));
  // Browser engines count a notch differently, and it is one all the same.
  for (const deltaY of [-53, -100, -120]) assert.equal(factorOf({ deltaX: 0, deltaY, ctrlKey: false }), 1.25);
  assert.equal(factorOf({ deltaX: 0, deltaY: 240, ctrlKey: false }), 1.25 ** -2);
  assert.ok(factorOf({ deltaX: 0, deltaY: 4, ctrlKey: true }) < 1);
});
