import assert from "node:assert/strict";
import { test } from "node:test";

import { kindOf, needsPhone } from "./kind.ts";

const kind = (name: string, mime: string | null = null) => kindOf({ name, mime });

test("what the phone says it is comes first, then its ending", () => {
  assert.equal(kind("IMG_1.HEIC", "image/heic"), "picture");
  assert.equal(kind("film", "video/mp4"), "video");
  assert.equal(kind("Note.m4a", "audio/mpeg"), "sound");
  assert.equal(kind("Contratto.PDF"), "pages");
  assert.equal(kind("notes.md"), "words");
  assert.equal(kind("list.json", "application/json"), "words");
  assert.equal(kind("photo.jpg"), "picture");
  assert.equal(kind("song.flac"), "sound");
});

test("what cannot be shown is said to be something else", () => {
  assert.equal(kind("app.apk", "application/vnd.android.package-archive"), "other");
  assert.equal(kind("archive.zip", "application/zip"), "other");
  assert.equal(kind("README"), "other");
  assert.equal(kind(".profile"), "other");
});

test("some pictures only the phone can read", () => {
  assert.ok(needsPhone({ name: "a.jpg", mime: "image/heif" }) && needsPhone({ name: "a.dng", mime: "image/x-adobe-dng" }));
  assert.ok(!needsPhone({ name: "a.jpg", mime: "image/jpeg" }));
});
