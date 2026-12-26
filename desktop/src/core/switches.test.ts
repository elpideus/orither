import assert from "node:assert/strict";
import { test } from "node:test";

import type { Access } from "./access";
import { askedAs, bySwitch, comesByItself, inTurn, waitsForHelper, wantsCable, withReasons } from "./switches.ts";

const off = (id: string, ...missing: string[]): Access => ({ id, state: "off", missing, limits: [] });
const ids = (groups: Access[][]) => groups.map((group) => group.map(({ id }) => id).join("+"));

const phone = [
  off("background", "battery", "autostart"),
  off("notifications", "notification-access"),
  off("messages", "notification-access"),
  off("touch", "accessibility"),
  off("calls", "permission:CALL_PHONE", "permission:READ_CALL_LOG"),
  off("typing", "accessibility"),
  off("photos", "permission:READ_MEDIA_IMAGES"),
  off("microphone", "permission:RECORD_AUDIO", "accessibility"),
];

test("what one switch covers is together, wherever it was in the list", () => {
  assert.deepEqual(ids(bySwitch(phone).map(({ items }) => items)), ["background", "notifications+messages", "touch+typing+microphone", "calls+photos"]);
});

test("the phone is asked once for a switch, and for each question", () => {
  assert.deepEqual(ids(inTurn(phone)), ["background", "notifications+messages", "touch+typing+microphone", "calls", "photos"]);
});

test("what still lacks a permission once its switch is on becomes a question of its own", () => {
  assert.deepEqual(ids(inTurn([off("microphone", "permission:RECORD_AUDIO")])), ["microphone"]);
});

test("what needs the cable is known, whatever else is missing", () => {
  assert.deepEqual([off("app-windows", "extended"), off("touch", "accessibility", "full-app"), off("background", "battery")].map(wantsCable), [true, true, false]);
});

test("a phone that was set up says what its helper waits for, and is not sent to the cable", () => {
  const said = (...restarts: string[]) => withReasons([off("app-windows", "extended"), off("restarts", ...restarts)])[0];
  assert.deepEqual(said("network"), off("app-windows", "network"));
  assert.equal(askedAs(said("autostart", "network")), "restarts");
  assert.deepEqual(said("wifi"), off("app-windows", "wifi"));
  assert.deepEqual(said("autostart"), off("app-windows", "starting"));
  assert.deepEqual([said("network"), said("wifi"), said()].map(comesByItself), [false, true, true]);
  assert.deepEqual([said("network"), said("wifi"), said()].map(wantsCable), [false, false, false]);
});

test("a phone whose Developer options are off says so of all that waits for its helper, and is not sent to the cable", () => {
  const items = withReasons([off("app-windows", "extended"), off("handoff", "extended"), off("restarts", "developer-options")]);
  assert.ok(items.every(({ missing }) => missing.join() === "developer-options"));
  assert.deepEqual([items.some(wantsCable), items.some(comesByItself)], [false, false]);
  assert.deepEqual(ids(inTurn(items)), ["app-windows+handoff+restarts"], "one switch turns all of it on");
  assert.equal(askedAs(items[0]), "restarts");
  assert.equal(waitsForHelper(items)?.id, "app-windows");
});

test("a phone that was never set up, or has no way back without the cable, is sent to it", () => {
  const never: Access = { id: "restarts", state: "never", missing: [], limits: [] };
  for (const restarts of [off("restarts", "extended"), off("restarts", "turned-off"), never]) {
    assert.equal(wantsCable(withReasons([off("handoff", "extended"), restarts])[0]), true);
  }
});

test("what waits for the helper is told from what waits for the person", () => {
  assert.equal(waitsForHelper([off("touch", "accessibility"), off("handoff", "wifi")])?.id, "handoff");
  assert.equal(waitsForHelper([off("touch", "accessibility")]), undefined);
});
