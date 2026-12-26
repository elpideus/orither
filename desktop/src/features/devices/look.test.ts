import assert from "node:assert/strict";
import { test } from "node:test";

import { brandOf, brandsLike, markFor } from "./brands.ts";
import { besides, DRAWN, drawnOf, kept, lookOf, type Said } from "./look.ts";

const poco: Said = {
  maker: "Xiaomi",
  brand: "POCO",
  model: "POCO F7",
  form: "phone",
  screen: { width: 1280, height: 2772, mm: [68, 148], corner: 130, cut: { kind: "hole", x: 604, y: 52, width: 72, height: 72 } },
};
const old: Said = { maker: "Xiaomi", brand: "Redmi", model: "Redmi Note 4", form: "phone", screen: { width: 1080, height: 1920, mm: [68, 121], corner: 0, cut: null } };

test("a phone is drawn from its own screen", () => {
  assert.equal(lookOf({ said: poco, chosen: {} }).screen, poco.screen);
  assert.equal(drawnOf(poco), "hole");
  assert.equal(drawnOf(old), "bezels");
  assert.equal(drawnOf({ ...poco, screen: { ...poco.screen!, cut: null } }), "plain");
  assert.equal(drawnOf({ ...poco, form: "fold" }), "fold");
});

test("a phone that has said nothing yet, or nonsense, looks like most phones", () => {
  assert.equal(lookOf({ said: null, chosen: {} }).form, "phone");
  for (const screen of [null, { ...poco.screen!, width: 0 }, { ...poco.screen!, height: 90_000 }]) {
    const look = lookOf({ said: { ...poco, screen }, chosen: {} });
    assert.ok(look.screen.height / look.screen.width > 2 && look.screen.height / look.screen.width < 2.4);
  }
  assert.equal(lookOf({ said: { ...poco, form: "tablet", screen: null }, chosen: {} }).screen.width, 2560);
});

test("a form that was chosen is drawn, and the phone's own one stays as the phone says", () => {
  assert.equal(lookOf({ said: poco, chosen: { drawn: "tablet" } }).form, "tablet");
  assert.equal(lookOf({ said: poco, chosen: { drawn: "hole" } }).screen, poco.screen);
  for (const drawn of DRAWN) assert.ok(lookOf({ said: null, chosen: { drawn } }).screen.width > 0);
});

test("only what differs from what the phone says is kept", () => {
  const looks = { name: "POCO F7", said: poco };
  assert.deepEqual(kept({ name: "POCO F7", brand: " POCO ", model: "", drawn: "hole" }, looks), {});
  assert.deepEqual(kept({ name: "  Work   phone ", colour: "blue" }, looks), { name: "Work phone", colour: "blue" });
  assert.deepEqual(kept({ brand: "Nothing", drawn: "drop" }, { name: "", said: null }), { brand: "Nothing", drawn: "drop" });
});

test("beside its name stands what the name does not say", () => {
  assert.equal(besides("POCO F7", { brand: "POCO", model: "POCO F7" }), "");
  assert.equal(besides("Galaxy A55", { brand: "Samsung", model: "Galaxy A55" }), "Samsung");
  assert.equal(besides("Kitchen", { brand: "Samsung", model: "Galaxy A55" }), "Samsung Galaxy A55");
  assert.equal(besides("Kitchen", { brand: "Redmi", model: "Redmi Note 4" }), "Redmi Note 4");
  assert.equal(besides("My Samsung", { brand: "Samsung", model: "" }), "");
  assert.equal(besides("phone", { brand: "", model: "" }), "");
});

test("a brand is known however it is written, and a stranger is not taken for one", () => {
  assert.equal(brandOf(" SAMSUNG")?.name, "Samsung");
  assert.equal(brandOf("LGE")?.name, "LG");
  for (const strange of ["", "unknown", "Samsungo", "mix"]) assert.equal(brandOf(strange), undefined, strange);
});

test("a brand without a mark has the mark of whose it is, and otherwise none", () => {
  assert.equal(markFor({ brand: "POCO", maker: "" })?.name, "Xiaomi");
  assert.equal(markFor({ brand: "Nokia", maker: "HMD Global" })?.name, "Nokia");
  assert.equal(markFor({ brand: "Acme", maker: "Motorola" })?.name, "Motorola");
  assert.equal(markFor({ brand: "Nothing", maker: "Nothing" }), undefined);
  assert.equal(markFor({ brand: "", maker: "" }), undefined);
});

test("typing finds brands, those that begin with it first", () => {
  assert.equal(brandsLike("no")[0].name, "Nothing");
  assert.deepEqual(brandsLike("mi").map(({ name }) => name), ["Xiaomi", "Redmi"]);
  assert.ok(brandsLike("").length > 20);
  assert.deepEqual(brandsLike("zzz"), []);
});
