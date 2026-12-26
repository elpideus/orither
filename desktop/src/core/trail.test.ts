import assert from "node:assert/strict";
import { test } from "node:test";

import { start, step, visit } from "./trail.ts";

const paths = ({ places, at }: ReturnType<typeof start>) => places.map(({ path }, index) => (index === at ? `[${path}]` : path)).join(" ");

test("back goes through pages inside pages, and on again", () => {
  let trail = ["settings", "settings/phones", "settings/phones/a", "files"].reduce((trail, path) => visit(trail, path), start("home"));
  trail = step(step(trail, -1), -1);
  assert.equal(paths(trail), "home settings [settings/phones] settings/phones/a files");
  assert.equal(trail.way, "out");
  assert.ok(trail.within);
  assert.equal(step(trail, 1).way, "in");
  assert.ok(!step(trail, 3).within);
  assert.equal(paths(visit(trail, "calls")), "home settings settings/phones [calls]");
});

test("there is nothing before the first place or after the last", () => {
  const trail = start("home");
  assert.equal(step(trail, -1), trail);
  assert.equal(step(trail, 1), trail);
  assert.equal(visit(trail, "home"), trail);
});

test("another choice on the same page takes the place of the last one", () => {
  const trail = visit(visit(start("home"), "sms/1"), "sms/2", true);
  assert.equal(paths(trail), "home [sms/2]");
  assert.equal(paths(visit(visit(trail, "sms/3"), "sms/2", true)), "home [sms/2]");
});

test("only so many places are kept", () => {
  const trail = Array.from({ length: 60 }, (_, index) => `sms/${index}`).reduce((trail, path) => visit(trail, path), start("home"));
  assert.equal(trail.places.length, 40);
  assert.equal(trail.places[trail.at].path, "sms/59");
});
