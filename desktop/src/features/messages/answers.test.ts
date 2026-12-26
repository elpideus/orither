import assert from "node:assert/strict";
import { test } from "node:test";

import { canSend, lookedAt, NOTHING, settled, UNSURE, whyNot, written } from "./answers.ts";

test("a text on its way can be neither changed nor sent again", () => {
  const going = { text: "At eight", sending: true };
  assert.equal(canSend(going), false);
  assert.equal(written(going, "At nine"), going);
  assert.equal(canSend({ text: " \n", sending: false }), false);
});

test("what was typed goes only once it is sent", () => {
  assert.deepEqual(settled("At eight", [], { is: "sent" }), NOTHING);
  assert.deepEqual(settled("At eight", [], { is: "refused", why: "Two conversations have this name." }), { text: "At eight", sending: false, problem: "Two conversations have this name." });
});

test("a text nobody confirmed is settled by the conversation itself", () => {
  const unsure = settled("ok", ["ok"], { is: "unknown" });
  assert.equal(unsure.text, "ok");
  assert.equal(unsure.problem, UNSURE);
  // The "ok" from before is not this one.
  assert.equal(lookedAt(unsure, ["ok"]), unsure);
  assert.deepEqual(lookedAt(unsure, ["ok", "ok"]), NOTHING);
  assert.deepEqual(lookedAt(written(unsure, "ok, at eight"), ["ok", "ok"]), { text: "ok, at eight", sending: false });
});

test("a conversation nobody had seen yet settles nothing", () => {
  const unsure = settled("ok", undefined, { is: "unknown" });
  assert.equal(lookedAt(unsure, ["ok"]), unsure);
  assert.equal(unsure.problem, UNSURE);
});

test("a notification that is there is not said to be gone", () => {
  assert.match(whyNot("number"), /doesn't say which number/);
  assert.match(whyNot(), /while the text's notification is on your phone/);
  assert.match(whyNot(undefined, true), /a text with a sign-in code/);
  // A word from a newer phone.
  assert.equal(whyNot("something else"), whyNot());
});
