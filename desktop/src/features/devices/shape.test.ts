import assert from "node:assert/strict";
import { test } from "node:test";

import { DRAWN, lookOf } from "./look.ts";
import { shapeOf } from "./shape.ts";

const looks = DRAWN.map((drawn) => ({ drawn, ...lookOf({ said: null, chosen: { drawn } }) }));
const whole = (value: number, density: number) => Math.abs(value * density - Math.round(value * density)) < 1e-6;

test("a phone fills its square, stands in its middle and leaves nothing out of it", () => {
  for (const { drawn, screen, form } of looks)
    for (const density of [1, 1.25, 1.5, 2, 3])
      for (const size of [16, 20, 24, 28, 40, 64, 132, 160]) {
        const { body, screen: inner, cut, keys } = shapeOf(screen, form, size, density);
        const says = `${drawn} ${size} ${density}`;
        assert.ok(Math.max(body.width, body.height) > size * 0.9, says);
        assert.ok(body.x >= 0 && body.y >= 0 && body.x + body.width <= size + 1e-9 && body.y + body.height <= size + 1e-9, says);
        assert.ok(Math.abs(body.x * 2 + body.width - size) < 1e-9, says);
        assert.ok(inner.x > body.x && inner.y > body.y && inner.width > 0 && inner.height > 0, says);
        assert.ok(inner.x + inner.width < body.x + body.width && inner.y + inner.height < body.y + body.height, says);
        for (const key of keys) assert.ok(key.x + key.width <= size + 1e-9, says);
        if (cut) assert.ok(cut.x >= inner.x - 1e-9 && cut.x + cut.width <= inner.x + inner.width + 1e-9 && cut.y >= inner.y, says);
      }
});

test("edges lie on whole pixels", () => {
  for (const { drawn, screen, form } of looks)
    for (const density of [1, 1.5, 2])
      for (const size of [20, 28, 40, 160]) {
        const { body, screen: inner } = shapeOf(screen, form, size, density);
        for (const value of [body.x, body.y, body.width, body.height, inner.x, inner.y, inner.width, inner.height]) assert.ok(whole(value, density), `${drawn} ${size} ${density}: ${value}`);
      }
});

test("each form is told from the others where it is small", () => {
  const seen = looks.map(({ screen, form }) => {
    const { body, screen: inner, cut, fold } = shapeOf(screen, form, 24);
    return JSON.stringify([body.width, body.height, inner.height, cut?.kind, fold]);
  });
  assert.equal(new Set(seen).size, seen.length);
});
