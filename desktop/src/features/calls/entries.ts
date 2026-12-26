import { Copy, MessageSquareText, Phone, Video } from "lucide-react";

import { announce } from "../../core/island";
import { call, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import type { Entry } from "../../ui/Menu";
import { useThreads } from "../chats";
import { placeOf } from "../chats/place";
import { useWritten, type Contact } from "./contacts";
import { dialled, sameNumber } from "./number";
import { dialNumber, placeCall } from "./state";

const failed = (error: unknown) => announce({ id: "call-failed", icon: Phone, title: "That call did not start", detail: String(error), tone: "problem", lasts: 12_000 });

const copy = (text: string) => void call("clipboard", "copy", { text });

/** What one can do with somebody's numbers: call, open the texts, copy. */
export function usePeopleEntries(away: boolean) {
  const { go } = useNav();
  const threads = useThreads().data;
  const phone = usePhone()?.id ?? "";
  const written = useWritten();
  return (all: string[], { name, apps = [] }: { name?: string | null; apps?: Contact["apps"] } = {}): Entry[] => {
    // A bank writes under its name, which nobody can call.
    const numbers = all.filter((number) => /\d{3}/.test(number));
    const thread = threads?.find(({ address }) => all.some((number) => sameNumber(number, address)));
    const several = numbers.length > 1;
    return [
      ...numbers.map((number) => ({ icon: Phone, label: several ? `Call ${written(number)}` : "Call", disabled: away, run: () => void dialNumber(number).catch(failed) })),
      ...apps.map(({ data, appLabel, video }) => ({ icon: video ? Video : Phone, label: `${appLabel} ${video ? "video call" : "call"}`, disabled: away, run: () => void placeCall(data).catch(failed) })),
      thread && { icon: MessageSquareText, label: "Open messages", run: () => go(placeOf(phone, thread.id)) },
      "line",
      ...numbers.map((number) => ({ icon: Copy, label: several ? `Copy ${written(number)}` : "Copy number", run: () => copy(dialled(written(number))) })),
      name && { icon: Copy, label: "Copy name", run: () => copy(name) },
    ];
  };
}
