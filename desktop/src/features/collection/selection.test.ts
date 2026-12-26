import assert from "node:assert/strict";
import { test } from "node:test";

import { caught, everything, NONE, only, still, stretched, toggled } from "./selection.ts";

const order = ["a", "b", "c", "d", "e"];
const all = ({ ids }: { ids: ReadonlySet<string> }) => [...ids].sort().join("");

test("Shift goes from where the last one was picked, back and forth", () => {
  const picked = only("c");
  assert.equal(all(stretched(picked, order, "e", false)), "cde");
  assert.equal(all(stretched(stretched(picked, order, "e", false), order, "b", false)), "bc");
  assert.equal(all(stretched(NONE, order, "b", false)), "ab");
  assert.equal(all(stretched({ ...only("gone") }, order, "b", false)), "ab");
});

test("Ctrl takes one along or lets go of it", () => {
  const two = toggled(only("a"), "c");
  assert.equal(all(two), "ac");
  assert.equal(all(toggled(two, "a")), "c");
  assert.equal(all(stretched(two, order, "e", true)), "acde");
});

test("a lasso takes what it touches, and what was selected with it if asked", () => {
  assert.equal(all(caught(only("a"), ["c", "d"], false)), "cd");
  assert.equal(all(caught(only("a"), ["c", "d"], true)), "acd");
  assert.equal(all(caught(only("a"), [], false)), "");
});

test("what is gone from the list is not selected any more", () => {
  const picked = everything(only("b"), order);
  assert.equal(still(picked, new Set(order)), picked);
  assert.deepEqual(still(picked, new Set(["a", "c"])), { ids: new Set(["a", "c"]), from: undefined, at: undefined });
});
