import assert from "node:assert/strict";
import { test } from "node:test";

import type { Message } from "../client.ts";
import { replaced, withChanged, withOlder, type Shown } from "./shown.ts";

const said = (id: string, at: number, text = id) => ({ id, at, text }) as Message;
const ids = ({ lines }: Shown) => lines.map(({ id }) => id).join(" ");
const shown: Shown = { lines: [said("b", 2), said("c", 3), said("d", 4)], more: true };

test("a message that changed is new, and the others stay the same objects", () => {
  const next = withChanged(shown, ["c"], [said("c", 3, "edited")]);
  assert.equal(next.lines[1].text, "edited");
  assert.equal(next.lines[0], shown.lines[0]);
  assert.equal(withChanged(shown, ["c"], [said("c", 3)]).lines[1], shown.lines[1]);
});

test("new messages go in their place, and one from before the first waits for its page", () => {
  assert.equal(ids(withChanged(shown, ["e", "cc", "a"], [said("e", 9), said("cc", 3), said("a", 1)])), "b c cc d e");
  assert.equal(ids(withChanged({ ...shown, more: false }, ["a"], [said("a", 1)])), "a b c d");
});

test("one that no longer comes is gone", () => {
  assert.equal(ids(withChanged(shown, ["c"], [])), "b d");
});

test("older pages go in front, once", () => {
  const older = withOlder(shown, { lines: [said("a", 1), said("b", 2)], more: false });
  assert.equal(ids(older), "a b c d");
  assert.equal(older.more, false);
});

test("everything again keeps what is as it was", () => {
  const next = replaced(shown, { lines: [said("b", 2), said("c", 3, "edited")], more: false });
  assert.equal(next.lines[0], shown.lines[0]);
  assert.equal(next.lines[1].text, "edited");
});
