import assert from "node:assert/strict";
import { test } from "node:test";

import { meant, named, naming, spelled, type Person } from "./mentions.ts";

const person = (name: string, me = false): Person => ({ id: `${name}@lid`, name, number: null, admin: false, me });

test("an @ at the start of a word names someone, up to the cursor", () => {
  assert.equal(naming("@ma", 3), "ma");
  assert.equal(naming("Ask @", 5), "");
  assert.equal(naming("ada@home", 8), null);
  assert.equal(naming("@mary is", 8), null);
});

test("people are found by any of their names, whatever the accents, and never oneself", () => {
  const people = [person("Ada", true), person("Émile Zola"), person("Anna Mezzo")];
  assert.deepEqual(meant(people, "zo").map(({ name }) => name), ["Émile Zola", "Anna Mezzo"]);
  assert.deepEqual(meant(people, "em").map(({ name }) => name), ["Émile Zola"]);
  assert.equal(meant(people, "").length, 2);
});

test("names go out as ids, and a name taken out again names nobody", () => {
  const chosen = new Map([["Ann", "1@lid"], ["Anna", "22:3@lid"], ["Bob", "3@lid"]]);
  assert.deepEqual(named("@Anna and @Ann", chosen), { text: "@22 and @1", mentions: ["22:3@lid", "1@lid"] });
});

test("a message written again names the same people", () => {
  const { text, chosen } = spelled("@22, see you", [{ user: "22", name: "Anna", id: "22@lid" }]);
  assert.equal(text, "@Anna, see you");
  assert.equal(named(text, chosen).text, "@22, see you");
});
