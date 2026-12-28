// Phones on the cable, made up. ?cable= takes the name of any state in cable-states.json, as the
// computer sends them ("none", "steps", "allow_long", "waits_install"…), or: found, stuck (their
// everyday names), crowded (two phones), long (every sentence long, in Italian, or missing),
// problem. ?brand=samsung or other gives other menus. sees("ready") moves on from the console.

import { emit } from "@tauri-apps/api/event";

import type { Cables, Row, Step } from "../features/setup/cable";
import recorded from "./cable-states.json";
import { shows } from "./showcase";

const params = new URLSearchParams(location.search);
/** The phone that they were recorded from. With ?show it is the one the showcase has. */
const states = (shows ? JSON.parse(JSON.stringify(recorded).replaceAll("POCO F7", "Pixel 9")) : recorded) as unknown as Record<string, Cables>;

type Screen = Partial<Step["screen"]>;
const step = (id: string, title: string, detail: string | null, path: string[], screen: Screen, help: string | null = null): Step => ({
  id,
  title,
  detail,
  help,
  path,
  search: null,
  watched: id === "debugging",
  screen: { title: "Settings", rows: screen.press ? [screen.press] : [], press: "", as: "row", times: null, tick: null, ...screen },
});

const debugging = (path: string[], detail = "Then tap OK.") => step("debugging", "Turn on “USB debugging”", detail, path, { title: "Developer options", press: "USB debugging", as: "switch" });
const typed = (what: Step, search: string): Step => ({ ...what, search });
const brands: Record<string, { name: string; steps: Step[] }> = {
  samsung: {
    name: "Galaxy A55",
    steps: [
      step("about", "Open “Software information”", null, ["Settings", "About phone"], { title: "About phone", press: "Software information" }),
      step("build", "Tap “Build number” 7 times", "If the phone has a PIN, it asks for it at the end.", [], { title: "Software information", press: "Build number", times: 7 }),
      debugging(["Settings", "Developer options"], "Is it grey? Turn off “Auto Blocker” first, under “Security and privacy”. You can turn it on again after setup."),
    ],
  },
  google: {
    name: "Pixel 9",
    steps: [
      typed(step("build", "Tap “Build number” 7 times", "If the phone has a PIN, it asks for it at the end.", ["Settings", "About phone"], { title: "About phone", press: "Build number", times: 7 }), "build number"),
      typed(debugging(["Settings", "System", "Developer options"], "Go back to the first page of Settings before you search. At the end, tap OK."), "usb debugging"),
    ],
  },
  other: {
    name: "your phone",
    steps: [
      step("about", "Open “About phone”", null, ["Settings"], { press: "About phone" }, "On a tablet it is “About tablet”."),
      step("build", "Tap “Build number” 7 times", "If the phone has a PIN, it asks for it at the end.", [], { title: "About phone", press: "Build number", times: 7 }, "Or type “Build number” in the search at the top of Settings."),
      debugging(["Settings", "System", "Developer options"]),
    ],
  },
};

const LONG = step(
  "debugging",
  "Attiva “Debug USB (Impostazioni di sicurezza)” e tocca “Consenti sempre da questo computer”",
  null,
  ["Impostazioni", "Impostazioni aggiuntive", "Opzioni sviluppatore e impostazioni aggiuntive"],
  {
    title: "Opzioni sviluppatore e impostazioni aggiuntive",
    rows: ["Consenti installazione app tramite USB", "Debug USB (Impostazioni di sicurezza)", "Revoca autorizzazioni debug USB", "Selezionaconfigurazioneusbpredefinita"],
    press: "Debug USB (Impostazioni di sicurezza)",
    as: "switch",
    times: 7,
    tick: "Consenti sempre il debug da questo computer",
  },
  "Su alcuni telefoni si trova in “Impostazioni aggiuntive”, in fondo all'elenco, sotto “Accessibilità” e “Data e ora”, oppure cercando “Debug USB” nella barra in alto.",
);

const names: Record<string, string> = { found: "steps", stuck: "allow_long" };
const copy = <T>(value: T): T => structuredClone(value);

function stateOf(name: string): Cables {
  if (name === "problem") return { phones: [], problem: { title: "Cables cannot be used right now", detail: "Orither's own tool for cables is missing from this copy. Install Orither again." } };
  if (name === "crowded") return { phones: [...copy(states.steps.phones), { ...copy(states.ready.phones[0]), id: "usb-2", name: "Galaxy A55" }], problem: null };
  const state = copy(states[names[name] ?? name] ?? states.none);
  const phone = state.phones[0];
  if (phone?.at === "steps" && name === "long") return state;
  if (phone?.at === "done") phone.peer = "poco";
  const brand = brands[params.get("brand") ?? ""];
  if (phone && brand) {
    phone.name = brand.name;
    if (phone.at === "steps") phone.steps = brand.steps;
  }
  return state;
}

let now: Cables;
if (params.get("cable") === "long") {
  now = copy(states.steps);
  const phone = now.phones[0];
  phone.name = "Redmi Note 13 Pro+ 5G di Maria Antonietta";
  if (phone.at === "steps") phone.steps = [LONG, { ...LONG, id: "build", detail: LONG.help }, { ...LONG, id: "about", title: "", detail: "", help: null, path: [], screen: { ...LONG.screen, title: "", as: "button" } }];
} else now = stateOf(params.get("cable") ?? "none");

const tell = () => void emit("notice", { feature: "setup", method: "cable", body: now, peer: null });

/** Shows another state, as if the phone had moved on. */
export function sees(name: string) {
  now = stateOf(name);
  tell();
}

let going: ReturnType<typeof setTimeout> | undefined;

/** Turns the rows on one by one, links after the second, and ends with everything on. */
function work(rows: Row[], skip: string[], joined: (name: string) => void) {
  const phone = now.phones[0];
  const list = rows.map((row): Row => (skip.includes(row.id) ? { ...row, state: "skipped" } : row));
  const next = () => {
    const doing = list.find(({ state }) => state === "now");
    if (doing) doing.state = "on";
    if (doing?.id === "link") joined(phone.name);
    const row = list.find(({ state }) => state === "will");
    if (row) row.state = "now";
    const { id, name, brand } = phone;
    now = { problem: null, phones: [row ? { id, name, brand, peer: null, at: "working", rows: copy(list), waits: null } : { id, name, brand, peer: "poco", at: "done", rows: copy(list), left: [], quicker: null, offline: null }] };
    tell();
    if (row) going = setTimeout(next, 900);
  };
  next();
}

export function cable(method: string, body: Record<string, unknown>, joined: (name: string) => void): unknown {
  const phone = now.phones[0];
  if (method === "open") return now;
  if (method === "words" && phone?.at === "steps") phone.words = body.language === "it" ? { language: "it", others: [{ id: "en", name: "English" }] } : { language: "en", others: [{ id: "it", name: "Italiano" }] };
  if (method === "start" && phone?.at === "ready") work(phone.rows, body.skip as string[], joined);
  if (method === "cancel" && phone && "rows" in phone) {
    clearTimeout(going);
    const rows = phone.rows.map((row): Row => (row.state === "on" ? { ...row, optional: false, note: row.optional ? "On. You can change this on the phone." : row.note } : { ...row, state: "will" }));
    now = { problem: null, phones: [{ id: phone.id, name: phone.name, brand: phone.brand, peer: phone.peer, at: "ready", app: null, rows }] };
  }
  if (method === "forget" || method === "again") now = stateOf(phone?.at === "working" ? "waits_network" : "ready");
  if (method === "skip") now = stateOf("done_restarts");
  if (method === "ask-again") now = stateOf("allow");
  if (method === "stop-program" || method === "restart-adb") now = stateOf("connecting");
  if (method === "driver" && phone?.at === "driver") {
    phone.searching = true;
    setTimeout(() => {
      phone.searching = false;
      phone.detail = "Windows found no driver. The phone's maker has one on its website.";
      phone.page = "https://example.com/driver";
      tell();
    }, 2000);
  }
  if (method !== "close" && method !== "start") tell();
  return null;
}
