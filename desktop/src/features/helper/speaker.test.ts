import assert from "node:assert/strict";
import { test } from "node:test";

import type { Activity } from "../../core/island";
import { speaker } from "./speaker.ts";

const icon = (() => null) as unknown as Activity["icon"];
const stopped = { icon, title: "Part of Orither is not running on your phone", tone: "problem" as const };
const runs = { icon, title: "All of Orither runs on your phone again" };

/** What is on the screen, by its title, while the helper speaks. */
function screen() {
  let on: string | undefined;
  const helper = speaker("helper", { announce: ({ title }) => (on = title), dismiss: () => (on = undefined) });
  return { helper, on: () => on };
}

test("what the helper does is said at once when nobody sets up a phone", () => {
  const { helper, on } = screen();
  helper.say(stopped);
  assert.equal(on(), stopped.title);
  helper.say(runs);
  assert.equal(on(), runs.title);
  helper.over();
  assert.equal(on(), undefined);
});

test("nothing of it lies over a setup, also while that waits for its cable", () => {
  const { helper, on } = screen();
  helper.say(stopped);
  helper.setupIsShown(true);
  assert.equal(on(), undefined);
  helper.say(stopped);
  assert.equal(on(), undefined);
  // What was said meanwhile may be long over by now.
  helper.setupIsShown(false);
  assert.equal(on(), undefined);
  helper.say(runs);
  assert.equal(on(), runs.title);
});
