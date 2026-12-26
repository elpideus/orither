import { useEffect, useRef, useState } from "react";

import { call, hearNotices, useNotice } from "../../core/link";
import { store } from "../../core/store";

export const SETUP = "setup";

/** Whether a setup is on the screen that is at work, waits for its cable, or has just ended. */
export const setupIsShown = store(false);

/** One thing to do on the phone, and what the phone shows while it is done, in its own words. */
export interface Step {
  id: string;
  title: string;
  detail: string | null;
  /** Another place to look, for whoever cannot find it. */
  help: string | null;
  /** The rows to tap before the one on `screen`, from Settings on. Empty where the step before ended there. */
  path: string[];
  /** What to type in the search at the top of Settings, where that is known to lead there. It is the shorter way, and `path` the other one. */
  search: string | null;
  /** The computer sees when it is done. */
  watched: boolean;
  screen: {
    title: string;
    rows: string[];
    /** The row, switch or button to tap. */
    press: string;
    as: "row" | "switch" | "button";
    /** How many times to tap it. */
    times: number | null;
    /** A box to tick first. */
    tick: string | null;
  };
}

/** Something the setup turns on, before, during and after it. */
export interface Row {
  id: string;
  title: string;
  detail: string | null;
  /** Whether it can be left out. */
  optional: boolean;
  state: "will" | "now" | "on" | "partly" | "asks" | "failed" | "skipped" | "turned-off";
  note: string | null;
}

/** Another program that has the phone, since only one can use it over the cable. */
export interface Holder {
  pid: number;
  name: string;
  folder: string;
  since: string;
  stoppable: boolean;
}

/** The languages the phone's menus can be named in, before the computer can read which one it has. */
export interface Words {
  language: string;
  others: { id: string; name: string }[];
}

export interface Stop {
  reason: string;
  title: string;
  detail: string;
  steps: Step[];
  /** What the button that goes on says. */
  again: string | null;
}

/** What the setup waits for on the phone. */
export interface Waits {
  id: string;
  step: Step;
  seconds: number | null;
  /** What the button says that leaves this one thing out, where it can be. */
  skip: string | null;
  /** What the button says that has the phone ask once more. Then nothing is open on it now. */
  again: string | null;
}

/** A phone on a cable, and what it waits for. */
export type Phone = { id: string; name: string; brand: string; peer: string | null } & (
  | { at: "steps"; steps: Step[]; words: Words }
  | { at: "connecting" }
  | { at: "allow"; step: Step; long: boolean }
  | { at: "unready"; detail: string }
  | { at: "driver"; detail: string; searching: boolean; page: string | null }
  | { at: "held"; holders: Holder[] }
  | { at: "ready"; rows: Row[]; app: string | null }
  | { at: "working"; rows: Row[]; waits: Waits | null }
  | { at: "paused"; rows: Row[] }
  | { at: "stopped"; rows: Row[]; stop: Stop }
  | {
      at: "done";
      rows: Row[];
      left: { id: string; title: string; detail: string }[];
      /** How the phone lets the setup do the rest itself, where a switch of its maker stands in the way. */
      quicker: string | null;
      /** What it takes before the cable can go, where only the cable reaches the phone now. */
      offline: string | null;
    }
);

export type At<Name extends Phone["at"]> = Extract<Phone, { at: Name }>;

/** What the computer sees on its cables. `problem` is about this computer, never about a phone. */
export interface Cables {
  phones: Phone[];
  problem: { title: string; detail: string } | null;
}

/** The phones on the cable. The computer watches and remembers; this only shows what it says, while it is shown. */
export function useCables(): Cables | undefined {
  const [cables, setCables] = useState<Cables>();
  const told = useRef(false);
  useEffect(() => {
    // A notice may overtake the answer, and is the newer of the two.
    const answered = (now: Cables) => void (told.current || setCables(now));
    const opened = hearNotices()
      .then(() => call<Cables>(SETUP, "open"))
      .then(answered, (error: unknown) => answered({ phones: [], problem: { title: "Cables cannot be used right now", detail: String(error) } }));
    return () => void opened.then(() => call(SETUP, "close")).catch(() => {});
  }, []);
  useNotice<Cables>(
    SETUP,
    "cable",
    (now) => {
      told.current = true;
      setCables(now);
    },
    { everyPhone: true },
  );
  return cables;
}
