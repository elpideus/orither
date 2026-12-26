import assert from "node:assert/strict";
import { test } from "node:test";

import { kindName } from "./kinds.ts";
import { arranged, type Entry } from "./sort.ts";

const entry = (name: string, size: number, modified: number, folder = false): Entry => ({ name, path: `/${name}`, folder, size, modified, mime: null });
const all = [entry("Scan 10.pdf", 5, 3), entry("DCIM", 0, 1, true), entry("Scan 9.pdf", 50, 2), entry("Alarms", 0, 9, true)];
const names = (order: Parameters<typeof arranged>[1]) => arranged(all, order).map(({ name }) => name);

test("folders come first whatever the order", () => {
  assert.deepEqual(names({ by: "name", down: false }), ["Alarms", "DCIM", "Scan 9.pdf", "Scan 10.pdf"]);
  assert.deepEqual(names({ by: "name", down: true }), ["DCIM", "Alarms", "Scan 10.pdf", "Scan 9.pdf"]);
});

test("by size, folders go by name", () => {
  assert.deepEqual(names({ by: "size", down: true }), ["Alarms", "DCIM", "Scan 9.pdf", "Scan 10.pdf"]);
});

test("by date, the newest first", () => {
  assert.deepEqual(names({ by: "modified", down: true }), ["Alarms", "DCIM", "Scan 10.pdf", "Scan 9.pdf"]);
});

test("by kind, those of one kind by name", () => {
  const some = [entry("b.jpg", 1, 1), entry("a.zip", 1, 1), entry("a.jpg", 1, 1), entry("Music", 0, 1, true)];
  assert.deepEqual(arranged(some, { by: "kind", down: false }).map(({ name }) => name), ["Music", "a.zip", "a.jpg", "b.jpg"]);
});

test("a kind is called what people call it", () => {
  const kind = (name: string, mime: string | null = null) => kindName({ name, mime, folder: false });
  assert.deepEqual([kind("x.jpg", "image/jpeg"), kind("x.pdf"), kind("x.apk"), kind("x.tar.gz", "application/gzip"), kind("x.md"), kind("x.odt", "application/vnd.oasis.opendocument.text"), kind("README")], ["Picture", "PDF", "App", "Archive", "Text", "ODT file", "File"]);
});
