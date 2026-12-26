import assert from "node:assert/strict";
import { test } from "node:test";

import { isRead, readUpTo } from "./read.ts";

test("a conversation is read until something newer comes", () => {
  const here = readUpTo({}, 7, 100);
  assert.ok(isRead(here, { id: 7, date: 100 }));
  assert.ok(!isRead(here, { id: 7, date: 101 }));
  assert.ok(!isRead(here, { id: "new:5550100", date: 1 }));
});

test("looking at what was there earlier makes nothing unread", () => {
  assert.deepEqual(readUpTo({ 7: 100 }, 7, 60), { 7: 100 });
});

test("what is remembered stays small, and the latest is in it", () => {
  let here = {};
  for (let id = 1; id <= 300; id++) here = readUpTo(here, id, id);
  assert.equal(Object.keys(here).length, 200);
  assert.ok(isRead(here, { id: 300, date: 300 }));
  assert.ok(!isRead(here, { id: 1, date: 1 }));
});
