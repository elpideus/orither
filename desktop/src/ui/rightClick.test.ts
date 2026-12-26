import assert from "node:assert/strict";
import { test } from "node:test";

import { liesOn, writesIn } from "./rightClick.ts";

test("the browser's menu comes in a field one writes in", () => {
  assert.ok(writesIn({ tagName: "INPUT", type: "search" }));
  assert.ok(writesIn({ tagName: "TEXTAREA", type: "textarea" }));
  assert.ok(writesIn({ tagName: "DIV", type: "", isContentEditable: true }));
  for (const type of ["checkbox", "range", "radio"]) assert.ok(!writesIn({ tagName: "INPUT", type }), type);
  assert.ok(!writesIn({ tagName: "BUTTON", type: "submit" }));
  assert.ok(!writesIn({ tagName: "DIV", type: "", isContentEditable: false }));
});

test("elsewhere it only comes on the selected words", () => {
  const words = [
    { left: 10, right: 90, top: 10, bottom: 30 },
    { left: 10, right: 40, top: 30, bottom: 50 },
  ];
  assert.ok(liesOn({ x: 80, y: 20 }, words));
  assert.ok(liesOn({ x: 20, y: 40 }, words));
  assert.ok(!liesOn({ x: 80, y: 40 }, words), "beside the end of the last line");
  assert.ok(!liesOn({ x: 20, y: 20 }, []));
});
