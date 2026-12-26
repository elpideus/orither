import assert from "node:assert/strict";
import { test } from "node:test";

import type { Last, Media } from "./client.ts";
import { said, saidBy } from "./words.ts";

const last = (more: Partial<Last>): Last => ({ id: "a", text: "", at: 1, mine: false, state: null, kind: null, name: null, from: "Charles", deleted: false, elsewhere: null, waiting: false, ...more });
const kinds: Media["kind"][] = ["image", "video", "gif", "voice", "audio", "document", "sticker", "location", "contact", "poll"];

test("a message without text says what it is, in the chat list and on Home alike", () => {
  const without: [Partial<Last>, string][] = [
    [{ waiting: true }, "Waiting for this message"],
    [{ elsewhere: "View once message" }, "View once message"],
    [{ kind: "document", name: "plan.pdf" }, "plan.pdf"],
    [{ kind: "voice" }, "Voice message"],
    [{ text: " \n" }, "Message"],
    ...kinds.map((kind): [Partial<Last>, string] => [{ kind }, said(last({ kind }))]),
  ];
  for (const [more, words] of without) {
    assert.ok(words.length > 2, JSON.stringify(more));
    assert.equal(said(last(more)), words);
    assert.equal(saidBy({ kind: "group", last: last(more) }), `Charles: ${words}`);
    assert.equal(saidBy({ kind: "direct", last: last(more) }), words);
    assert.equal(saidBy({ kind: "direct", last: last({ ...more, mine: true }) }), `You: ${words}`);
  }
  assert.equal(new Set(kinds.map((kind) => said(last({ kind })))).size, kinds.length, "each kind has words of its own");
});

test("a deleted message says who deleted it, once", () => {
  assert.equal(saidBy({ kind: "group", last: last({ deleted: true }) }), "This message was deleted");
  assert.equal(saidBy({ kind: "group", last: last({ deleted: true, mine: true }) }), "You deleted this message");
});

test("of a long message the first line with words shows", () => {
  assert.equal(said(last({ text: "\n\nTea at four?\nBring biscuits" })), "Tea at four?");
  assert.equal(said(last({ text: "The nest", kind: "image" })), "The nest");
  assert.equal(saidBy({ kind: "direct", last: null }), "");
});
