import assert from "node:assert/strict";
import { test } from "node:test";

import { canBeReady, getFor, notReady, readyHere, wordsOn, type Device } from "./devices.ts";

const device = (id: Device["id"], how: Device["how"], more: Partial<Device> = {}): Device => ({ id, on: false, blocked: null, how, ...more });

test("a device is only named where programs list one", () => {
  assert.match(wordsOn(device("speaker", { kind: "device", name: "Orither Speaker" })), /as “Orither Speaker”/);
  assert.doesNotMatch(wordsOn(device("speaker", { kind: "copy" })), /Orither Speaker/);
  assert.match(wordsOn(device("microphone", { kind: "cable", name: "CABLE Output (VB-Audio Virtual Cable)" })), /choose “CABLE Output \(VB-Audio Virtual Cable\)”/);
  assert.match(wordsOn(device("camera", { kind: "device", name: "Orither Camera", restart: true })), /started again/);
});

test("why it cannot be used comes first, and then that it was stopped at the phone", () => {
  const cable = device("microphone", { kind: "cable", get: "https://vb-audio.com/Cable/" }, { blocked: "Windows needs a virtual cable for this." });
  assert.equal(wordsOn(cable), "Windows needs a virtual cable for this.");
  assert.equal(getFor(cable), "https://vb-audio.com/Cable/");
  const stopped = device("camera", { kind: "device", name: "Orither Camera" }, { stopped: true });
  assert.match(wordsOn(stopped), /^Stopped on your phone/);
  assert.equal(getFor(stopped), undefined);
  assert.match(wordsOn({ ...stopped, taken: true }), /^Another computer uses it now/);
});

test("only what this computer is ready for is promised", () => {
  const [microphone, speaker, camera] = (["microphone", "speaker", "camera"] as const).map((id) => device(id, null));
  assert.equal(readyHere([microphone, speaker, camera]), "Clipboard, microphone, speaker and camera");
  const missing = { ...camera, blocked: "Needs a one-time setup.", setup: true };
  assert.equal(readyHere([microphone, speaker, missing]), "Clipboard, microphone and speaker");
  assert.equal(readyHere([missing]), "Clipboard");
  assert.deepEqual(notReady([microphone, speaker, missing]), [missing]);
  assert.deepEqual(notReady(undefined), []);
  assert.ok(canBeReady(missing) && !canBeReady({ ...missing, setup: false }));
});
