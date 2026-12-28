import { Copy, MessageCircle, MessageSquareText } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useMemo, type ReactNode } from "react";

import { call, useAgainInFront, useAgainOnceRead, useCall, useNotice, usePhone, type Remote } from "../../core/link";
import { listed, spring } from "../../core/motion";
import { useNav } from "../../core/nav";
import { remember, setting, useSetting } from "../../core/settings";
import { store } from "../../core/store";
import { Avatar, Button, when } from "../../ui/kit";
import { menuOf } from "../../ui/Menu";
import { Bone, RowBones, Skeleton } from "../../ui/Skeleton";
import { Unread } from "../../ui/Unread";
import { useWritten } from "../calls/contacts";
import { pictureOf, useClient, useNativeChats, usePictureVersions, wantChat } from "../whatsapp/client";
import { formatted } from "../whatsapp/format";
import { openChat, useInbox, useWeb } from "../whatsapp/shared";
import { saidBy } from "../whatsapp/words";
import { placeOf } from "./place";
import { isRead, readUpTo, type ReadHere } from "./read";
import "./chats.css";

/** A conversation, wherever it is held. */
export interface Conversation {
  id: string;
  from: "WhatsApp" | "Messages";
  name: string;
  picture?: string;
  /** More than one person writes there. */
  group?: boolean;
  /** The last thing said. */
  last: string;
  unread: number;
  /** Marked unread by hand. */
  marked?: boolean;
  muted?: boolean;
  at: number;
  /** Has it opened, once `page` shows. */
  want: () => void;
  page: string;
}

export interface Thread {
  /** Android's own number for it, or the phone's word where it reads only what arrives. */
  id: number | string;
  address: string;
  name: string | null;
  snippet: string;
  date: number;
  /** How many of its texts. */
  unread: number;
  /** Whether it can be answered from here now. Phones from before 0.7 do not say. */
  reply?: boolean;
  /** Why not, where that is not that its notification is gone: "number", as the notification leaves open whose it is. */
  why?: string;
}

/** Says who a text is from or a conversation with: by name, else by number. */
export function useThreadName() {
  const written = useWritten();
  return useCallback(({ name, address }: Pick<Thread, "name" | "address">) => name ?? written(address), [written]);
}

/** Counts the texts that this computer tried to send, of which the phone says nothing by itself. */
const sent = store(0);
export const textSent = () => sent.set(sent.get() + 1);

/**
 * Asks anew when the phone's texts may read differently: one came in or was read, this computer
 * sent one, or the phone can do more or less than before. Older texts need its helper, which starts
 * after the phone has connected. Of what the person writes there the phone says nothing, so the
 * window asks when it comes to the front.
 */
export function useNewTexts(texts: Remote<unknown>) {
  const { reload } = texts;
  useAgainOnceRead(texts);
  useAgainInFront(texts);
  useNotice("sms", "received", reload);
  // One was read on the phone or another computer, or its notification was put away.
  useNotice("sms", "changed", reload);
  useNotice("access", "changed", reload);
  useEffect(() => sent.subscribe(reload), [reload]);
}

/** The phone's text messages as it tells of them. */
function useTold(): Remote<Thread[]> {
  const threads = useCall<Thread[]>("sms", "threads");
  useNewTexts(threads);
  // They go by the contacts' names.
  useNotice("calls", "contacts-changed", threads.reload);
  return threads;
}

const readHere = (phone: string) => `texts.read.${phone}`;
const NOTHING_READ: ReadHere = {};

/** The person has a conversation before them, up to its text of `until`. */
export const markRead = (phone: string, id: Thread["id"], until: number) => remember(readHere(phone), readUpTo(setting(readHere(phone), NOTHING_READ), id, until));

/** The phone's text messages, one entry for each person. What was read here is read at once, before the phone knows. */
export function useThreads(): Remote<Thread[]> {
  const told = useTold();
  const [here] = useSetting(readHere(usePhone()?.id ?? ""), NOTHING_READ);
  const data = useMemo(() => told.data?.map((thread) => (thread.unread > 0 && isRead(here, thread) ? { ...thread, unread: 0 } : thread)), [told.data, here]);
  return { ...told, data };
}

/** Tells the phone what was read here, also while it was away, so that the phone and other computers know. Mounted once. */
export function useTellRead() {
  const { data, away } = useTold();
  const phone = usePhone()?.id ?? "";
  const [here] = useSetting(readHere(phone), NOTHING_READ);
  useEffect(() => {
    if (away) return;
    for (const thread of data ?? []) {
      if (thread.unread > 0 && isRead(here, thread)) void call("sms", "read", { thread: thread.id, until: here[thread.id] }, phone).catch(() => {});
    }
  }, [data, away, here, phone]);
}

/** WhatsApp's newest chats: from Orither's own client while it is linked, else from the phone's notifications. */
export function useWhatsAppChats(): { chats: Conversation[]; loading: boolean; allowed: boolean } {
  const client = useClient();
  const native = useNativeChats();
  const versions = usePictureVersions();
  const inbox = useInbox();
  if (client?.mode === "native" && client.linked) {
    const chats = (native ?? []).filter(({ archived }) => !archived);
    return {
      loading: native === undefined,
      allowed: true,
      chats: chats.map((chat) => ({
        id: chat.id,
        from: "WhatsApp",
        name: chat.title,
        picture: pictureOf(chat.id, versions[chat.id] ?? 0),
        group: chat.kind === "group",
        last: saidBy(chat),
        unread: chat.unread,
        marked: chat.marked,
        muted: chat.muted,
        at: chat.at,
        want: () => wantChat(chat.id),
        page: "whatsapp",
      })),
    };
  }
  return {
    loading: inbox.data === undefined && inbox.loading && !inbox.away,
    allowed: inbox.data?.allowed ?? true,
    chats: (inbox.data?.chats ?? []).map((chat) => ({ id: chat.id, from: "WhatsApp", name: chat.title, last: chat.last, unread: chat.unread, at: chat.time, want: () => openChat(chat), page: "whatsapp" })),
  };
}

export function useTextChats(): { chats: Conversation[]; loading: boolean } {
  const threads = useThreads();
  const phone = usePhone()?.id ?? "";
  const threadName = useThreadName();
  return {
    loading: threads.data === undefined && threads.loading && !threads.away,
    chats: (threads.data ?? []).map((thread) => ({ id: String(thread.id), from: "Messages", name: threadName(thread), last: thread.snippet, unread: thread.unread, at: thread.date, want: () => {}, page: placeOf(phone, thread.id) })),
  };
}

/** How many WhatsApp chats wait. */
export function useWhatsAppUnread(): number {
  const client = useClient();
  const web = useWeb();
  const inbox = useInbox();
  if (client?.mode === "native" && client.linked) return client.unread;
  const waiting = inbox.data?.chats.filter(({ unread }) => unread > 0).length ?? 0;
  // What WhatsApp Web counted last is nothing to go by once it is stopped.
  return client?.mode === "web" ? Math.max(web?.unread ?? 0, waiting) : waiting;
}

export function useTextsUnread(): number {
  return useThreads().data?.filter(({ unread }) => unread > 0).length ?? 0;
}

/** The last thing said in a chat, and how much of it waits. */
export function LastLine({ unread, marked = false, muted, children }: Pick<Conversation, "unread" | "marked" | "muted"> & { children: ReactNode }) {
  return (
    <span className="chat-last">
      <span dir="auto" data-unread={unread > 0 || marked}>{children}</span>
      <Unread count={unread} marked={marked} muted={muted} />
    </span>
  );
}

function Row({ chat }: { chat: Conversation }) {
  const { go } = useNav();
  const open = () => {
    chat.want();
    go(chat.page);
  };
  const entries = () => [
    { icon: chat.from === "WhatsApp" ? MessageCircle : MessageSquareText, label: `Open in ${chat.from}`, run: open },
    chat.last !== "" && { icon: Copy, label: "Copy the last message", run: () => void call("clipboard", "copy", { text: chat.last }) },
  ];
  return (
    <button type="button" className="row" onClick={open} {...menuOf(chat.name, entries)}>
      <Avatar name={chat.name} src={chat.picture} group={chat.group} />
      <strong dir="auto">{chat.name}</strong>
      <span className="meta">
        {chat.from === "WhatsApp" ? "WhatsApp" : "Text"}
        {chat.at > 0 && ` · ${when(chat.at)}`}
      </span>
      <LastLine {...chat}>{formatted(chat.last)}</LastLine>
    </button>
  );
}

const SHOWN = 10;

export interface NewestChats {
  chats: Conversation[];
  loading: boolean;
  /** Whether the phone lets Orither see WhatsApp's notifications. */
  allowed: boolean;
}

/** WhatsApp's chats and the phone's texts together, newest first. */
export function useNewestChats(): NewestChats {
  const { chats, loading, allowed } = useWhatsAppChats();
  const texts = useTextChats();
  return { chats: [...chats, ...texts.chats].sort((a, b) => b.at - a.at).slice(0, SHOWN), loading: loading || texts.loading, allowed };
}

/** Home's list of chats. */
export function ChatList({ newest: { chats, loading, allowed } }: { newest: NewestChats }) {
  return (
    <section className="home-list" aria-labelledby="home-chats">
      <h2 id="home-chats">Chats</h2>
      {!allowed && (
        <p className="home-none">
          WhatsApp chats show here once the phone lets Orither see notifications.
          <Button onClick={() => void call("whatsapp", "allow")}>Turn on</Button>
        </p>
      )}
      {chats.length === 0 &&
        (loading ? (
          <Skeleton className="home-rows" on="group">
            <RowBones count={SHOWN} picture={<Bone round width={36} />} />
          </Skeleton>
        ) : (
          <p className="home-none">New chats show here as they arrive.</p>
        ))}
      <motion.ul layout transition={spring.glide} className="home-rows">
        <AnimatePresence initial={false} mode="popLayout">
          {chats.map((chat, at) => (
            <motion.li key={`${chat.from}/${chat.id}`} {...listed(at)}>
              <Row chat={chat} />
            </motion.li>
          ))}
        </AnimatePresence>
      </motion.ul>
    </section>
  );
}
