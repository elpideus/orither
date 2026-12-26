import assert from "node:assert/strict";
import { test } from "node:test";

import { decoded } from "./decoded.ts";

const buffer = (...bytes: number[]) => new Uint8Array(bytes).buffer as ArrayBuffer;

test("words are read as they were written", () => {
  assert.equal(decoded(new TextEncoder().encode("Però, 日本").buffer as ArrayBuffer, false), "Però, 日本");
  assert.equal(decoded(buffer(0x50, 0x65, 0x72, 0xf2), false), "Però");
  assert.equal(decoded(buffer(0xff, 0xfe, 0x41, 0x00), false), "A");
  assert.equal(decoded(buffer(0xfe, 0xff, 0x00, 0x41), false), "A");
  assert.equal(decoded(buffer(), false), "");
});

test("a letter cut in two at the end does not make the rest foreign", () => {
  const bytes = new TextEncoder().encode("è però");
  assert.equal(decoded(bytes.slice(0, -1).buffer as ArrayBuffer, true), "è per");
});
