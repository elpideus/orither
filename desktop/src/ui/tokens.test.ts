import assert from "node:assert/strict";
import { test } from "node:test";

import { milliseconds } from "./tokens.ts";

test("a time is the same however the build wrote it", () => {
  assert.equal(milliseconds("220ms"), 220);
  assert.equal(milliseconds(" .22s"), 220);
  assert.equal(milliseconds("1ms"), 1);
  assert.equal(milliseconds("2s"), 2000);
  assert.equal(milliseconds("0s"), 0);
  assert.equal(milliseconds(""), 0);
});
