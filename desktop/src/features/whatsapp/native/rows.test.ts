import assert from "node:assert/strict";
import { test } from "node:test";

import type { Media, Message } from "../client.ts";
import { rowsOf, type Row } from "./rows.ts";

const NOON = new Date(2026, 10, 3, 12).getTime();
const MINUTE = 60_000;

const said = (id: string, from: string, minute: number, more: Partial<Message> = {}): Message => ({
  id, from, from_id: from, mine: from === "me", text: "", at: NOON + minute * MINUTE, media: null, album: null, link: null, mentions: [], quote: null,
  reactions: [], votes: [], state: null, error: null, elsewhere: null, waiting: false, forwarded: false, edited: false, deleted: false, ...more,
});
const photo = (id: string, from: string, minute: number, more: Partial<Message> = {}) => said(id, from, minute, { media: { kind: "image" }, ...more });
const drawn = (rows: Row[]) =>
  rows.filter(({ kind }) => kind !== "day").map((row) => (row.kind === "album" ? row.messages.map(({ id }) => id).join("+") : row.kind === "message" ? row.message.id : row.kind));

test("an album WhatsApp marks is one, with captions, and with someone speaking in between", () => {
  const rows = rowsOf([photo("a", "mary", 0, { album: "A", text: "The nest" }), said("b", "charles", 1, { text: "Oh!" }), photo("c", "mary", 1, { album: "A" })], null);
  assert.deepEqual(drawn(rows), ["a+c", "b"]);
});

test("pictures sent close together with nothing in between are an album too", () => {
  const video = photo("c", "mary", 2, { media: { kind: "video" } });
  assert.deepEqual(drawn(rowsOf([photo("a", "mary", 0), photo("b", "mary", 1), video], null)), ["a+b+c"]);
  // Not another person's, nor much later, nor with words in between.
  assert.deepEqual(drawn(rowsOf([photo("a", "mary", 0), photo("b", "charles", 0), photo("c", "charles", 9)], null)), ["a", "b", "c"]);
  assert.deepEqual(drawn(rowsOf([photo("a", "mary", 0), said("b", "mary", 0, { text: "And" }), photo("c", "mary", 0)], null)), ["a", "b", "c"]);
});

test("a picture that says something, a sticker, a round video and a deleted one stand alone", () => {
  const alone: Partial<Message>[] = [
    { text: "Look" },
    { deleted: true },
    { quote: { id: "q", from: "me", mine: true, text: "Where?", kind: null, thumb: null } },
    ...(["sticker", "gif"] as Media["kind"][]).map((kind) => ({ media: { kind } })),
    { media: { kind: "video", round: true } },
  ];
  for (const more of alone) assert.deepEqual(drawn(rowsOf([photo("a", "mary", 0), photo("b", "mary", 0, more), photo("c", "mary", 0)], null)), ["a", "b", "c"], JSON.stringify(more));
});

test("days and the first unread message are marked, and part an album", () => {
  const rows = rowsOf([photo("a", "mary", -24 * 60), photo("b", "mary", 0), photo("c", "mary", 0)], { from: "c", count: 1 });
  assert.deepEqual(rows.map(({ kind }) => kind), ["day", "message", "day", "message", "unread", "message"]);
});

test("a person's name and corner show on the first of what they say together", () => {
  const rows = rowsOf([said("a", "mary", 0), said("b", "mary", 5), said("c", "mary", 30), said("d", "me", 30)], null);
  assert.deepEqual(rows.map((row) => row.kind === "message" && row.first), [false, true, false, true, true]);
});

test("two thousand messages take a moment, not a frame each", () => {
  const many = Array.from({ length: 2_000 }, (_, at) => (at % 3 ? said(`${at}`, at % 2 ? "mary" : "me", at, { text: "Hello" }) : photo(`${at}`, "mary", at)));
  const start = performance.now();
  assert.ok(rowsOf(many, null).length > 1_000);
  assert.ok(performance.now() - start < 60);
});
