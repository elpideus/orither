import assert from "node:assert/strict";
import { test } from "node:test";

import type { Phone } from "./cable";
import { follow, label, shown, type Kept } from "./several.ts";

const phone = (id: string, at: Phone["at"], name = "Pixel 9") => ({ id, at, name });

/** What the screen shows after each of these lists of phones, the newest first in each. */
function seen(...lists: ReturnType<typeof phone>[][]): (string | undefined)[] {
  let kept: Kept = { came: [] };
  return lists.map((phones) => {
    kept = follow(kept, phones);
    return shown(phones, kept.picked)?.id;
  });
}

test("a phone plugged in while another is being set up does not take its place", () => {
  const working = phone("a", "working");
  assert.deepEqual(seen([phone("a", "ready")], [working], [phone("b", "ready"), working]), ["a", "a", "a"]);
  // Also when its cable is out for a moment, and once it is done.
  assert.deepEqual(seen([working], [phone("b", "ready"), phone("a", "paused")], [phone("b", "ready"), phone("a", "done")]), ["a", "a", "a"]);
});

test("the next phone shows when it is plugged in after the first is done, or the first goes", () => {
  assert.deepEqual(seen([phone("a", "working")], [phone("a", "done")], [phone("b", "ready"), phone("a", "done")]), ["a", "a", "b"]);
  assert.deepEqual(seen([phone("a", "working")], [phone("b", "ready"), phone("a", "working")], [phone("b", "ready"), phone("a", "done")], [phone("b", "ready")]), ["a", "a", "a", "b"]);
});

test("a screen opened later begins with the phone that is being set up", () => {
  assert.deepEqual(seen([phone("b", "ready"), phone("a", "working")]), ["a"]);
});

test("nothing new gives back what was kept, so the screen is not drawn for ever", () => {
  const phones = [phone("b", "ready"), phone("a", "working")];
  const kept = follow({ came: [] }, phones);
  assert.equal(follow(kept, phones), kept);
});

test("phones of one model have numbers that stay theirs", () => {
  const [a, b] = [phone("a", "working"), phone("b", "ready")];
  const { came } = follow(follow({ came: [] }, [a]), [b, a]);
  assert.deepEqual([label([b, a], came, "a"), label([b, a], came, "b")], ["Pixel 9 1", "Pixel 9 2"]);
  assert.equal(label([b, phone("a", "paused")], came, "a"), "Pixel 9 1");
  assert.equal(label([phone("c", "ready", "POCO F7"), a], ["a", "c"], "c"), "POCO F7");
});
