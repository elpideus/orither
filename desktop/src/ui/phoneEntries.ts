import { ImagePlus, MonitorSmartphone, Send, SlidersHorizontal, Smartphone } from "lucide-react";

import { focusedId, select, type PeerStatus } from "../core/link";
import { viewScreen } from "../features/apps/screen";
import { editLook } from "../features/devices/editing";
import { sendFiles } from "../features/files/send";
import type { Entry } from "./Menu";

/** What one can do with a phone, wherever it is shown. What it is done with comes into focus first. */
export function phoneEntries(phone: PeerStatus, go: (path: string) => void): Entry[] {
  const withIt = (then: () => unknown) => () => void select(phone.id).then(then).catch(() => {});
  return [
    phone.id !== focusedId() && { icon: Smartphone, label: "Show this phone", run: withIt(() => {}) },
    { icon: MonitorSmartphone, label: "View screen", disabled: !phone.online, run: withIt(viewScreen) },
    { icon: Send, label: "Send files", disabled: !phone.online, run: withIt(() => sendFiles()) },
    "line",
    { icon: ImagePlus, label: "Change name and picture", run: () => editLook(phone.id) },
    { icon: SlidersHorizontal, label: "Settings of this phone", run: () => go(`settings/phones/${phone.id}`) },
  ];
}
