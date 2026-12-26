import assert from "node:assert/strict";
import { test } from "node:test";

import { called, isForPhotos, mayGoInto, rest, roughly, share } from "./plan.ts";

test("things go into any folder but the one they are in, themselves, and what is inside them", () => {
  const picked = ["/s/DCIM/Trip", "/s/DCIM/a.jpg"];
  for (const folder of ["/s/Download", "/s/DCIM/Trip 2", "/s"]) assert.equal(mayGoInto(folder, picked), true, folder);
  for (const folder of ["/s/DCIM", "/s/DCIM/Trip", "/s/DCIM/Trip/Day 1"]) assert.equal(mayGoInto(folder, picked), false, folder);
  assert.equal(mayGoInto("/s/Download", []), false);
});

test("how much is here counts the files before", () => {
  assert.equal(share([100, 300], { index: 0, done: 50 }), 0.125);
  assert.equal(share([100, 300], { index: 1, done: 100 }), 0.5);
  assert.equal(share([100, undefined], { index: 0, done: 50 }), undefined);
  assert.equal(share([0], { index: 0, done: 0 }), undefined);
});

test("how long the rest takes is told once it can be known", () => {
  assert.equal(rest(0.25, 10), 30);
  assert.equal(rest(0.25, 0.3), undefined);
  assert.equal(rest(0, 10), undefined);
  assert.equal(rest(undefined, 10), undefined);
  assert.equal(rest(0.75, 10, 0.5), 10, "half of it was here from the drag before");
  assert.equal(rest(0.5, 10, 0.5), undefined);
});

test("a time is said as one says it", () => {
  const said = [3, 12, 50, 59, 100, 240, 3500, 9000].map(roughly);
  assert.deepEqual(said, ["a few seconds", "about 20 seconds", "about 50 seconds", "about a minute", "about 2 minutes", "about 4 minutes", "about 58 minutes", "about 3 hours"]);
});

test("one thing has its name, and several are counted", () => {
  assert.equal(called(["/home/ada/Heron at dawn.jpg"]), "Heron at dawn.jpg");
  assert.equal(called(["C:\\Users\\ada\\Trip\\"]), "Trip");
  assert.equal(called(["/a", "/b"]), "2 items");
});

test("only what the page of photos shows goes there", () => {
  for (const path of ["/home/ada/Heron at dawn.JPG", "C:\\Users\\Ada\\marsh.mp4", "/home/ada/Holidays", "/home/ada/a.heic"]) assert.equal(isForPhotos(path), true, path);
  for (const path of ["/home/ada/Contract.pdf", "/home/ada/song.mp3", "/home/ada/notes.txt", "/home/ada/app.apk"]) assert.equal(isForPhotos(path), false, path);
});
