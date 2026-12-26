import assert from "node:assert/strict";
import { test } from "node:test";

import { openedOn, placeOf } from "./place.ts";

const rest = (path: string) => path.slice("sms/".length);

test("a conversation is open on the phone it was opened on, and on no other", () => {
  assert.equal(openedOn("poco", rest(placeOf("poco", 2))), "2");
  assert.equal(openedOn("poco", rest(placeOf("poco", "new:+39 333"))), "new:+39 333");
  assert.equal(openedOn("work", rest(placeOf("poco", 2))), undefined);
});

test("nothing is open until somebody opens it", () => {
  assert.equal(openedOn("poco", ""), undefined);
});
