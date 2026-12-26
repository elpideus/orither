import assert from "node:assert/strict";
import { test } from "node:test";

import { swiper } from "./swipe.ts";

test("a swipe is one step, however long it rolls on, and the next one another", () => {
  const steps: number[] = [];
  const wheel = swiper((by) => steps.push(by));
  for (let at = 0; at < 40; at++) wheel({ deltaX: 20, timeStamp: at * 16 });
  assert.deepEqual(steps, [1]);
  for (let at = 0; at < 10; at++) wheel({ deltaX: -20, timeStamp: 1_000 + at * 16 });
  assert.deepEqual(steps, [1, -1]);
});

test("a little sideways while scrolling is none", () => {
  const steps: number[] = [];
  const wheel = swiper((by) => steps.push(by));
  for (let at = 0; at < 20; at++) wheel({ deltaX: at % 2 ? 9 : -8, timeStamp: at * 16 });
  assert.deepEqual(steps, []);
});
