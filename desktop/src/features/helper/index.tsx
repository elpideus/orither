import { useEffect, useRef } from "react";
import { RotateCcw, Smartphone, TriangleAlert } from "lucide-react";

import type { Feature } from "../../core/feature";
import { announce, dismiss } from "../../core/island";
import { call, useNotice } from "../../core/link";
import { useStore } from "../../core/store";
import { setupIsShown } from "../setup/cable";
import { speaker } from "./speaker";

const ID = "helper";
const SETTLED_LASTS = 8_000;
/** Long enough to read why it stopped, and what to do. */
const EXPLAINED_LASTS = 15_000;

const says = speaker(ID, { announce, dismiss });

/** What a phone does not do without its helper. */
const WAITS = "Older texts, app windows and copying from the phone without a tap wait until all of it runs again.";

/**
 * Tells what happens while the computer starts Orither's helper on the phone without a cable, and
 * why it had stopped: the helper dies with the phone's USB debugging, as when another computer
 * switches it to Wi-Fi. The phone stays connected meanwhile, and does most things by itself.
 */
function Ambient() {
  const atSetup = useStore(setupIsShown);
  useEffect(() => says.setupIsShown(atSetup), [atSetup]);
  // Why the helper stopped, while the computer starts it again.
  const stopped = useRef<string | null>(null);
  useNotice<{ why: string }>(ID, "lost", ({ why }) => {
    stopped.current = why;
    says.say({
      icon: TriangleAlert,
      title: "Part of Orither stopped on your phone",
      detail: `${why} ${WAITS}`,
      tone: "problem",
    });
  });
  useNotice(ID, "waking", () =>
    says.say({
      icon: RotateCcw,
      title: stopped.current ? "Starting the rest of Orither on your phone again" : "Starting the rest of Orither on your phone",
      detail: stopped.current ?? "Over Wi-Fi, no cable needed",
    }),
  );
  useNotice(ID, "rehearsing", () =>
    says.say({ icon: RotateCcw, title: "Setting up restarts", detail: "So your phone needs no cable after one" }),
  );
  const askAgain = (phone?: string) => ({ label: "Ask again", run: () => void call(ID, "rehearse", {}, phone).catch(() => {}) });
  useNotice(ID, "asking", (_, phone) =>
    says.say({
      icon: Smartphone,
      title: "Check your phone",
      detail: "Tap Allow, with Always allow on this network ticked. Nothing there? Tap Orither's notification on the phone.",
      action: askAgain(phone ?? undefined),
    }),
  );
  useNotice<{ title: string; detail: string; again: boolean; phone: string }>(ID, "rehearsed", ({ title, detail, again, phone }) => {
    stopped.current = null;
    says.say({ icon: again ? Smartphone : RotateCcw, title, detail, action: again ? askAgain(phone) : undefined, lasts: again ? EXPLAINED_LASTS : SETTLED_LASTS });
  });
  useNotice(ID, "woke", () => says.over());
  useNotice<{ why: string }>(ID, "back", ({ why }) => {
    stopped.current = null;
    says.say({ icon: RotateCcw, title: "All of Orither runs on your phone again", detail: why, lasts: EXPLAINED_LASTS });
  });
  useNotice<{ error: string; network: boolean; phone: string }>(ID, "failed", ({ error, network, phone }) =>
    says.say({
      icon: TriangleAlert,
      title: "Part of Orither is not running on your phone",
      detail: `${error} ${WAITS}`,
      action: network ? { label: "Ask again", run: () => void call(ID, "start", { phone }).catch(() => {}) } : undefined,
      lasts: stopped.current ? undefined : EXPLAINED_LASTS,
      tone: "problem",
    }),
  );
  return null;
}

export const helper: Feature = { id: ID, title: "Helper", icon: RotateCcw, Ambient };
