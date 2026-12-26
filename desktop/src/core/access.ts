import { useMemo } from "react";

import { call, useCall, useNotice, usePhone, type Remote } from "./link";
import { wantsCable, withReasons } from "./switches";

/** One thing a phone can do for this computer, and what it takes, as the phone says it. */
export interface Access {
  id: string;
  /** `asks`: works, with a question on the phone each time. `never`: this phone cannot. */
  state: "ready" | "asks" | "off" | "never";
  missing: string[];
  limits: string[];
  /** The phone cannot tell whether it is on. */
  unsure?: boolean;
}

/** What each thing is called, and what is lost while it is off, the most worth turning on first. */
export const ACCESS: Record<string, { title: string; off: string; also?: string[] }> = {
  background: { title: "Stay connected", off: "The phone may drop the connection to save battery.", also: ["battery"] },
  restarts: { title: "Back after a restart", off: "After the phone restarts, app windows, older texts and copying from it do not come back by themselves.", also: ["reboot", "autostart"] },
  notifications: { title: "Notifications", off: "Notifications from the phone do not show here." },
  messages: { title: "Text messages", off: "Texts from the phone do not show here.", also: ["sms"] },
  touch: { title: "Touch", off: "You can see the phone's screen, but not click in it.", also: ["mouse", "click", "control"] },
  typing: { title: "Typing", off: "This keyboard does not write on the phone.", also: ["keyboard"] },
  calls: { title: "Calls", off: "You cannot make or answer calls here." },
  contacts: { title: "Contacts", off: "Calls and texts show numbers instead of names." },
  photos: { title: "Photos", off: "Photos on the phone do not show here.", also: ["gallery"] },
  files: { title: "Files", off: "Files on the phone do not show here." },
  microphone: { title: "Microphone", off: "Apps here cannot use the phone's microphone." },
  camera: { title: "Camera", off: "Apps here cannot use the phone's camera.", also: ["webcam"] },
  speaker: { title: "Speaker", off: "This computer cannot play sound on the phone." },
  clipboard: { title: "Clipboard", off: "What you copy on the phone does not come here.", also: ["copy", "paste"] },
  whatsapp: { title: "WhatsApp chats", off: "New chats do not show here." },
  apps: { title: "Open apps on the phone", off: "Apps do not open on the phone from here." },
  "app-windows": { title: "Open the phone's apps here", off: "Apps open on the phone instead." },
  screen: { title: "See the phone's screen", off: "The phone's screen cannot be shown here." },
  handoff: { title: "Send apps to this computer", off: "An app open on the phone cannot continue here.", also: ["hand-off", "continue"] },
};

const MISSING: Record<string, string> = {
  accessibility: "Orither's switch under Accessibility",
  "notification-access": "notification access",
  battery: "unrestricted battery use",
  autostart: "Autostart",
  "restricted-settings": "Android's restricted settings for Orither",
  "background-windows": "opening windows from the background",
  "all-files": "access to all files",
};

const LIMITS: Record<string, string> = {
  "asks-each-time": "The phone asks each time.",
  "stops-at-lock": "Stops when the phone locks.",
  "new-only": "Only what is new from now on.",
  "by-tap": "With a tap on the phone.",
  "some-only": "Only those you chose on the phone.",
  "phone-screen": "On the phone's own screen.",
  "no-sound": "Without its sound.",
  "codes-hidden": "Your phone hides sign-in codes from other devices.",
  "passwords-hidden": "Android leaves password fields out of the picture.",
};

/** "Needs notification access and Autostart." Plain permissions go unsaid, since the phone asks for them by name. */
export function needs(access: Access): string {
  if (wantsCable(access)) return "Plug it in once to turn it on.";
  if (access.missing.includes("developer-options")) return "Developer options are off on your phone. Turn them on again there, with USB debugging.";
  if (access.missing.includes("network")) return "Allow Orither on this Wi‑Fi, on the phone.";
  if (access.missing.includes("wifi")) return "This comes back once the phone is on a Wi‑Fi where you allowed Orither.";
  if (access.missing.includes("starting")) return "This comes back by itself in a moment. If it does not, plug the phone in once.";
  const words = access.missing.map((what) => MISSING[what]).filter(Boolean);
  if (words.length === 0) return "";
  return `Needs ${words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words.at(-1)}` : words[0]}.`;
}

export const limits = (access: Access) => access.limits.map((limit) => LIMITS[limit]).filter(Boolean).join(" ");

/** The person switched it off on the phone, so it is theirs to switch on: said once, quietly, and never pressed. */
export const isTurnedOff = ({ missing }: Access) => missing.includes("turned-off");

export interface Allowed {
  items: Access[];
  /** Whether the phone has the wider control that a one-time setup gives. */
  engine: boolean;
}

/** What a phone allows, kept up to date. An app from before 0.7 cannot say, and answers an error. */
export function useAccess(peer?: string): Remote<Allowed> {
  const focused = usePhone();
  const target = peer ?? focused?.id;
  const access = useCall<Allowed>("access", "list", {}, target);
  useNotice("access", "changed", (_, from) => void (from === target && access.reload()), { everyPhone: true });
  const { data } = access;
  const said = useMemo(() => data && { ...data, items: withReasons(data.items) }, [data]);
  return { ...access, data: said };
}

/** Opens what turns something on, on the phone; says where to look there. */
export function askFor(id: string, peer?: string): Promise<{ shown: "screen" | "notification" }> {
  return call("access", "ask", { id }, peer);
}
