import assert from "node:assert/strict";
import { test } from "node:test";

import { initial } from "./initial.ts";

test("a name stands by its first letter or digit", () => {
  assert.equal(initial("anna"), "A");
  assert.equal(initial("~ Émile"), "É");
  assert.equal(initial("3 Italia"), "3");
});

test("a bare number has no letter to stand for it", () => {
  for (const number of ["5550100", "+393331234567", "+39 333 123 4567", "(555) 010-0100", "", "🎉"]) assert.equal(initial(number), undefined, number);
});
