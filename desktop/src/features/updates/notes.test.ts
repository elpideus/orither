import assert from "node:assert/strict";
import { test } from "node:test";

import { points } from "./notes.ts";

test("each point is one line, without headings and marks", () => {
  assert.deepEqual(points("## Before you update\n\n- **Nothing to do.** Your phones stay.\n\n### Starting\n\n* They are in the `brand` folder.\n**Full changelog:** x\n"), [
    [{ text: "Nothing to do. Your phones stay." }],
    [{ text: "They are in the brand folder." }],
  ]);
});

test("a link shows its words and leads to its page", () => {
  assert.deepEqual(points("- **Orither has a website**, [elpideus.github.io/orither](https://elpideus.github.io/orither/), in ten languages."), [
    [
      { text: "Orither has a website, " },
      { text: "elpideus.github.io/orither", address: "https://elpideus.github.io/orither/" },
      { text: ", in ten languages." },
    ],
  ]);
  assert.deepEqual(points("- [One](https://a.example/) and [two](https://b.example/)")[0].map((piece) => piece.address), ["https://a.example/", undefined, "https://b.example/"]);
});

test("brackets that are no link stay as they are", () => {
  assert.deepEqual(points("- A list [1] (see below), [this](file:///etc)"), [[{ text: "A list [1] (see below), [this](file:///etc)" }]]);
});
