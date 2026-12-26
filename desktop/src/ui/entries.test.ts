import assert from "node:assert/strict";
import { test } from "node:test";

import { boxOf, byLetter, placed, tidy, type Entry } from "./entries.ts";

const item = (label: string) => ({ label, run: () => {} });
const words = (entries: Entry[]) => tidy(entries).map((entry) => (entry === "line" ? "-" : entry.label));

test("a menu has what applies, and lines only between that", () => {
  assert.deepEqual(words(["line", item("Copy"), false, "line", null, "line", item("Delete"), "line", undefined]), ["Copy", "-", "Delete"]);
  assert.deepEqual(words([false, "line"]), []);
});

const room = { width: 1000, height: 600 };
const menu = { width: 200, height: 300 };

test("a menu opens with its corner at the pointer, and turns round at the window's edges", () => {
  assert.deepEqual(placed(boxOf({ x: 100, y: 100 }), menu, room), { left: 100, top: 100, origin: "top left" });
  assert.deepEqual(placed(boxOf({ x: 950, y: 100 }), menu, room), { left: 750, top: 100, origin: "top right" });
  assert.deepEqual(placed(boxOf({ x: 950, y: 580 }), menu, room), { left: 750, top: 280, origin: "bottom right" });
});

test("a menu too large for either side stays in the window", () => {
  assert.deepEqual(placed(boxOf({ x: 100, y: 290 }), { width: 200, height: 570 }, room), { left: 100, top: 22, origin: "top left" });
  assert.equal(placed(boxOf({ x: 100, y: 300 }), { width: 200, height: 900 }, room).top, 8);
  assert.equal(placed(boxOf({ x: 60, y: 10 }), { width: 200, height: 20 }, { width: 220, height: 600 }).left, 12);
});

test("a menu of a button opens beside it, not on it", () => {
  const button = { left: 700, right: 800, top: 40, bottom: 72 };
  assert.deepEqual(placed(button, menu, room, "end"), { left: 600, top: 78, origin: "top right" });
  assert.deepEqual(placed({ ...button, top: 520, bottom: 552 }, menu, room), { left: 700, top: 214, origin: "bottom left" });
  assert.deepEqual(placed({ ...button, left: 20, right: 120 }, menu, room, "end"), { left: 20, top: 78, origin: "top left" });
});

test("a letter goes to the next entry that begins with it", () => {
  const labels = ["Open", "Copy", "Clear", "Öffnen"];
  assert.equal(byLetter(labels, -1, "c"), 1);
  assert.equal(byLetter(labels, 1, "C"), 2);
  assert.equal(byLetter(labels, 2, "c"), 1);
  assert.equal(byLetter(labels, 0, "x"), -1);
});
