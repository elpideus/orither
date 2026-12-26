import assert from "node:assert/strict";
import { test } from "node:test";

import { readable } from "./readable.ts";

test("whoever has no name goes by a number one can read, wherever they are named", () => {
  const told = {
    title: "+393331234567",
    number: "+393331234567",
    at: 5,
    draft: null,
    last: { from: "+442079460018", text: "+393331234567", mine: false },
    lines: [{ from_id: "393331234567@s.whatsapp.net", reactions: [{ from: "+393331234567", emoji: "x" }], mentions: [{ user: "393331234567", name: "Mary" }] }],
  };
  assert.deepEqual(readable(told), {
    title: "+39 333 123 4567",
    number: "+39 333 123 4567",
    at: 5,
    draft: null,
    last: { from: "+44 20 7946 0018", text: "+393331234567", mine: false },
    lines: [{ from_id: "393331234567@s.whatsapp.net", reactions: [{ from: "+39 333 123 4567", emoji: "x" }], mentions: [{ user: "393331234567", name: "Mary" }] }],
  });
});
