import assert from "node:assert/strict";
import { test } from "node:test";

import { arrange, index, match, query, rank, TIER, type Subject } from "./rank.ts";

const find = (typed: string, subjects: (string | (Subject & { worth?: number }))[], limit = 10) =>
  rank(
    query(typed),
    subjects.map((subject) => {
      const full = typeof subject === "string" ? { title: subject } : subject;
      return { item: full.title, indexed: index(full), worth: "worth" in full ? (full.worth ?? 0) : 0 };
    }),
    limit,
  ).map(({ item }) => item);

const marked = (typed: string, title: string) => match(query(typed), index({ title }))?.marks.map(([from, to]) => title.slice(from, to));

test("the start of a name comes before the start of a word, then a middle, then loose letters", () => {
  assert.deepEqual(find("ma", ["Google Maps", "Maps", "Gmail", "Mastodon"]), ["Maps", "Mastodon", "Google Maps", "Gmail"]);
  assert.deepEqual(find("tel", ["Hotel", "My Tel", "Telegram", "Trenitalia"]), ["Telegram", "My Tel", "Hotel", "Trenitalia"]);
});

test("accents and case do not matter, either way round", () => {
  assert.deepEqual(find("citta", ["Città"]), ["Città"]);
  assert.deepEqual(find("CITTÀ", ["Citta"]), ["Citta"]);
  assert.deepEqual(find("strasse", ["Straße"]), ["Straße"]);
  assert.deepEqual(find("lodz", ["Łódź"]), ["Łódź"]);
});

test("several words match in any order, each half typed", () => {
  assert.deepEqual(find("goo ma", ["Google Maps", "Google Mail", "Maps"]), ["Google Mail", "Google Maps"]);
  assert.deepEqual(find("maps goo", ["Google Maps"]), ["Google Maps"]);
  assert.deepEqual(find("maps news", ["Google Maps"]), []);
});

test("initials find a name, humps and digits included", () => {
  assert.deepEqual(find("gm", ["Google Maps", "Gmail"]), ["Gmail", "Google Maps"]);
  assert.deepEqual(find("yt", ["YouTube", "Clock"]), ["YouTube"]);
  assert.deepEqual(find("pd", ["Poste Italiane", "Play Developer 2"]), ["Play Developer 2"]);
});

test("a space in the wrong place does not hide a name", () => {
  assert.deepEqual(find("face book", ["Facebook"]), ["Facebook"]);
  assert.deepEqual(find("whats app", ["WhatsApp"]), ["WhatsApp"]);
  assert.deepEqual(find("7eleven", ["7-Eleven"]), ["7-Eleven"]);
});

test("letters in order find a name only when they are close and start a word", () => {
  assert.deepEqual(find("wap", ["WhatsApp"]), ["WhatsApp"]);
  assert.deepEqual(find("spfy", ["Spotify", "Calendar"]), ["Spotify"]);
  assert.deepEqual(find("cse", ["Communication and settings for everyone"]), []);
});

test("what is used most decides between equal matches only", () => {
  assert.deepEqual(find("s", [{ title: "Strava" }, { title: "Spotify", worth: 4 }, { title: "My Stuff", worth: 90 }]), ["Spotify", "Strava", "My Stuff"]);
});

test("other words a thing goes by count for less than its name", () => {
  const settings = [{ title: "Start with this computer", also: ["autostart", "boot"] }, { title: "Autostart helper" }];
  assert.deepEqual(find("autostart", settings), ["Autostart helper", "Start with this computer"]);
  assert.deepEqual(find("start boot", settings), ["Start with this computer"]);
});

test("a person is found by a few digits of their number", () => {
  const people = [{ title: "Marta Rinaldi", numbers: ["+39 333 123 4567"] }];
  assert.deepEqual(find("333 12", people), ["Marta Rinaldi"]);
  assert.deepEqual(find("+39 333", people), ["Marta Rinaldi"]);
  assert.deepEqual(find("12", people), []);
});

test("names in other scripts are found as they are typed", () => {
  assert.deepEqual(find("寶", ["淘寶", "支付宝"]), ["淘寶"]);
  assert.deepEqual(find("ябр", ["Ябраузер"]), ["Ябраузер"]);
  assert.deepEqual(find("카카", ["카카오톡"]), ["카카오톡"]);
  assert.deepEqual(find("हिन्दी", ["हिन्दी कीबोर्ड"]), ["हिन्दी कीबोर्ड"]);
});

test("marks the letters that were typed", () => {
  assert.deepEqual(marked("citta", "La Città"), ["Città"]);
  assert.deepEqual(marked("gm", "Google Maps"), ["G", "M"]);
  assert.deepEqual(marked("goo ma", "Google Maps"), ["Goo", "Ma"]);
});

test("nothing typed finds nothing", () => {
  assert.deepEqual(find("", ["Maps"]), []);
  assert.deepEqual(find(" - ", ["Maps"]), []);
});

test("a kind found by name stands above one found by chance", () => {
  const groups = [
    { name: "apps", results: [{ tier: TIER.inside, marks: [] }] },
    { name: "people", results: [{ tier: TIER.prefix, marks: [] }] },
    { name: "chats", results: [] },
    { name: "settings", results: [{ tier: TIER.also, marks: [] }] },
  ];
  assert.deepEqual(
    arrange(groups).map(({ name }) => name),
    ["people", "settings", "apps"],
  );
});

test("four hundred apps take a few milliseconds", () => {
  const apps = Array.from({ length: 400 }, (_, at) => ({ item: at, indexed: index({ title: `Some Long App Name Number ${at} Città` }), worth: 0 }));
  const started = performance.now();
  for (const typed of ["s", "so", "som", "some l", "citta", "xyz"]) rank(query(typed), apps, 8);
  assert.ok(performance.now() - started < 60);
});
