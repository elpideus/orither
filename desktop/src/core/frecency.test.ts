import assert from "node:assert/strict";
import { test } from "node:test";

import { counted, worth, type Uses } from "./frecency.ts";

const day = 24 * 3_600_000;

test("a use fades by half in ten days", () => {
  const uses = counted({}, "maps", 0);
  assert.equal(worth(uses.maps, 0), 1);
  assert.equal(worth(uses.maps, 10 * day), 0.5);
});

test("used often long ago gives way to used lately", () => {
  let uses: Uses = {};
  for (let time = 0; time < 5; time++) uses = counted(uses, "old", 0);
  for (let time = 0; time < 2; time++) uses = counted(uses, "new", 30 * day);
  assert.ok(worth(uses.new, 30 * day) > worth(uses.old, 30 * day));
});

test("keeps only the most used", () => {
  let uses: Uses = { least: { score: 0.01, at: 0 } };
  for (let index = 0; index < 120; index++) uses = counted(uses, `app${index}`, 0);
  assert.equal(Object.keys(uses).length, 120);
  assert.equal(uses.least, undefined);
});
