import assert from "node:assert/strict";
import { test } from "node:test";

import { ask } from "./ask.ts";

/** Fails with each of `errors` in turn, then answers with how often it was asked. */
function phone(...errors: string[]) {
  let asked = 0;
  return () => {
    const error = errors[asked++];
    return error ? Promise.reject(new Error(error)) : Promise.resolve(asked);
  };
}

test("a question lost with its connection is asked once more", async () => {
  assert.equal(await ask(phone("reading the texts: connection lost"), 0), 2);
  await assert.rejects(ask(phone("connection lost", "connection lost"), 0), /connection lost/);
});

test("a phone that says no is not asked again", async () => {
  await assert.rejects(ask(phone("Your phone can't show texts yet"), 0), /can't show texts/);
});
