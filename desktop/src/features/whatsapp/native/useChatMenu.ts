import { Archive, ArchiveRestore, Bell, BellOff, Mail, MailOpen, Pin, PinOff } from "lucide-react";
import { useCallback, useRef, type MouseEvent } from "react";

import { announce } from "../../../core/island";
import { call } from "../../../core/link";
import { openMenu, under, type Entry, type Point } from "../../../ui/Menu";
import type { NativeChat } from "../client";
import { MUTES, PINNED, attempt } from "./act";

export type Menued = (chat: NativeChat, where: MouseEvent | Element) => void;

/** What can be done with a chat, from its row and from its header. `open` is the one that is open. */
export function useChatMenu(chats: NativeChat[] | undefined, open: string | null, onClose: () => void): Menued {
  const set = (chat: NativeChat, how: object) => void attempt("Not changed", "set_chat", { chat: chat.id, ...how });
  const itemsFor = (chat: NativeChat, at: Point): Entry[] => {
    const unread = chat.unread > 0 || chat.marked;
    const pin = () => {
      if (!chat.pinned && (chats ?? []).filter(({ pinned }) => pinned).length >= PINNED) return announce({ id: "whatsapp-pin", icon: Pin, title: `WhatsApp pins ${PINNED} chats`, detail: "Unpin one first.", lasts: 5_000 });
      set(chat, { pinned: !chat.pinned });
    };
    return [
      unread
        ? { icon: MailOpen, label: "Mark as read", run: () => void call("whatsapp", "read", { chat: chat.id }).catch(() => {}) }
        : {
            icon: Mail,
            label: "Mark as unread",
            run: () => {
              // Left open, it would be read again at once.
              if (chat.id === open) onClose();
              set(chat, { marked: true });
            },
          },
      { icon: chat.pinned ? PinOff : Pin, label: chat.pinned ? "Unpin" : "Pin", run: pin },
      chat.muted
        ? { icon: Bell, label: "Unmute", run: () => set(chat, { muted_until: 0 }) }
        : // Once the first menu is gone, so that the second gives the focus back where the first would have.
          { icon: BellOff, label: "Mute…", run: () => void setTimeout(() => openMenu(at, "Mute", mutes(chat))) },
      { icon: chat.archived ? ArchiveRestore : Archive, label: chat.archived ? "Take out of the archive" : "Archive", run: () => set(chat, { archived: !chat.archived }) },
    ];
  };
  const mutes = (chat: NativeChat): Entry[] => MUTES.map(([label, until]) => ({ icon: BellOff, label, run: () => set(chat, { muted_until: until() }) }));
  // Made anew at every drawing, while the rows are drawn only when their chat changed.
  const menu = useRef<Menued>(() => {});
  menu.current = (chat, where) => {
    const at = where instanceof Element ? under(where) : { x: where.clientX, y: where.clientY };
    openMenu(where, chat.title, itemsFor(chat, at));
  };
  return useCallback<Menued>((chat, where) => menu.current(chat, where), []);
}
