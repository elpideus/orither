import { useSyncExternalStore } from "react";

import { useNotice } from "../../../core/link";
import { store } from "../client";
import { readable } from "../readable";

export interface Typing {
  from: string;
  state: "typing" | "recording";
}

export interface Presence {
  online: boolean;
  last_seen: number | null;
}

const typing = store<Record<string, Typing>>({});
const presences = store<Record<string, Presence>>({});
const ends = new Map<string, ReturnType<typeof setTimeout>>();
/** WhatsApp says it again every few seconds while it goes on; one whose end got lost ends by itself. */
const TYPING_LASTS = 12_000;

function stopped(chat: string) {
  clearTimeout(ends.get(chat));
  const { [chat]: _, ...others } = typing.get();
  typing.set(others);
}

/** Hears who types and who is online, while the page is there. */
export function useLive() {
  useNotice<{ chat: string; from: string; state: string }>("whatsapp", "typing", ({ chat, from, state }) => {
    if (state !== "typing" && state !== "recording") return stopped(chat);
    clearTimeout(ends.get(chat));
    ends.set(chat, setTimeout(() => stopped(chat), TYPING_LASTS));
    typing.set({ ...typing.get(), [chat]: readable({ from, state }) });
  });
  useNotice<{ chat: string } & Presence>("whatsapp", "presence", ({ chat, online, last_seen }) => presences.set({ ...presences.get(), [chat]: { online, last_seen } }));
  // Who is online is not known without a connection.
  useNotice<{ state: string }>("whatsapp", "client", ({ state }) => state !== "online" && presences.set({}));
}

export const useTyping = (chat: string): Typing | undefined => useSyncExternalStore(typing.subscribe, () => typing.get()[chat]);
export const usePresence = (chat: string): Presence | undefined => useSyncExternalStore(presences.subscribe, () => presences.get()[chat]);
