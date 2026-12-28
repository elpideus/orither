import { Copy, KeyRound, MessageSquareText } from "lucide-react";
import { memo, type MouseEvent, type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { Feature } from "../../core/feature";
import { needs, useAccess } from "../../core/access";
import { useFront } from "../../core/front";
import { announce } from "../../core/island";
import { call, type PeerStatus, useCall, useNotice, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { waitsForHelper } from "../../core/switches";
import { OffNotice, OffPage, TurnOn, useOff } from "../../ui/Access";
import { Avatar, CopyButton, Empty, Loaded, Notice, PageHead, Search, when } from "../../ui/kit";
import { menuOf, onEscape, openMenu } from "../../ui/Menu";
import { Bone, BubbleBones, RowBones, Skeleton, Words } from "../../ui/Skeleton";
import { rowOf, useRows } from "../../ui/useRows";
import { useWritten } from "../calls/contacts";
import { usePeopleEntries } from "../calls/entries";
import { LastLine, markRead, useNewTexts, useTellRead, useTextsUnread, useThreadName, useThreads, type Thread } from "../chats";
import { openedOn, placeOf } from "../chats/place";
import { index, query, rank } from "../search/rank";
import { Answer } from "./Answer";
import { findCode } from "./code";
import "./messages.css";

interface Message {
  id: string;
  body: string;
  date: number;
  incoming: boolean;
}

const copy = (text: string) => void call("clipboard", "copy", { text });

const threadBones = (
  <Skeleton className="split-list" on="surface" open="down">
    <RowBones picture={<Bone round width={36} />} />
  </Skeleton>
);
/** A conversation before its texts are there, and before it is known whose it is. */
const textBones = (
  <Skeleton className="conversation" open="up">
    <BubbleBones />
  </Skeleton>
);
const conversationBones = (
  <Skeleton className="pane whole">
    <div className="pane-head">
      <Bone round width={32} />
      <h2>
        <Words wide="9rem" />
      </h2>
    </div>
    <div className="conversation">
      <BubbleBones />
    </div>
  </Skeleton>
);

function Bubble({ message }: { message: Message }) {
  const code = message.incoming ? findCode(message.body) : null;
  const entries = () => [
    code !== null && { icon: KeyRound, label: `Copy the code ${code}`, run: () => copy(code) },
    { icon: Copy, label: "Copy the whole text", run: () => copy(message.body) },
  ];
  return (
    <>
      <div dir="auto" className="bubble" data-mine={!message.incoming} {...menuOf("Text message", entries)}>
        {message.body}
      </div>
      {code && <CopyButton text={code} label={`Copy ${code}`} />}
    </>
  );
}

function Conversation({ phone, thread, write }: { phone: PeerStatus; thread: Thread; write?: object }) {
  const messages = useCall<Message[]>("sms", "messages", { thread: thread.id }, phone.id);
  useNewTexts(messages);
  const written = useWritten();
  const threadName = useThreadName();
  const mine = useMemo(() => messages.data?.filter(({ incoming }) => !incoming).map(({ body }) => body), [messages.data]);
  const end = useRef<HTMLDivElement>(null);
  const newest = messages.data?.at(-1)?.id;
  const front = useFront();
  const until = messages.data?.at(-1)?.date;
  useEffect(() => {
    if (front && until !== undefined && thread.unread > 0) markRead(phone.id, thread.id, until);
  }, [front, until, thread.unread, thread.id, phone.id]);
  // In braces: scrolling answers a promise in newer browsers, which React would take for a clean-up.
  useLayoutEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [newest]);
  return (
    <div className="pane shown">
      <div className="pane-head">
        <Avatar name={threadName(thread)} size={32} />
        <h2 dir="auto" className="selectable">{threadName(thread)}</h2>
        {thread.name && <span className="count selectable">{written(thread.address)}</span>}
      </div>
      <Loaded remote={messages} skeleton={textBones}>
        {(data) => (
          <div className="conversation">
            {data.map((message, at) => {
              const earlier = data[at - 1];
              const gap = !earlier || message.date - earlier.date > 3_600_000;
              return (
                <div key={message.id} className="bubble-row comes" data-mine={!message.incoming}>
                  {gap && <p className="bubble-time">{when(message.date)}</p>}
                  <Bubble message={message} />
                </div>
              );
            })}
            <div ref={end} />
          </div>
        )}
      </Loaded>
      <Answer phone={phone} thread={thread} mine={mine} write={write} />
    </div>
  );
}

interface RowProps {
  thread: Thread;
  name: string;
  open: boolean;
  tabIndex: number;
  onOpen: (thread: Thread) => void;
  onMenu: (thread: Thread, event: MouseEvent) => void;
}

/** Drawn again only when something of its own changes: there may be a thousand, and the keyboard walks through them. */
const ThreadRow = memo(function ThreadRow({ thread, name, open, tabIndex, onOpen, onMenu }: RowProps) {
  return (
    <button type="button" className="row" data-row={thread.id} tabIndex={tabIndex} data-selected={open} aria-current={open} onClick={() => onOpen(thread)} onContextMenu={(event) => onMenu(thread, event)}>
      <Avatar name={name} />
      <strong dir="auto">{name}</strong>
      <time>{when(thread.date)}</time>
      <LastLine unread={thread.unread}>{thread.snippet}</LastLine>
    </button>
  );
});

function Page() {
  const phone = usePhone();
  const { rest, go } = useNav();
  const threads = useThreads();
  const threadName = useThreadName();
  const people = usePeopleEntries(threads.away);
  const off = useOff("messages");
  // Without its helper the phone has only the texts whose notifications it saw.
  const works = useAccess().data?.items ?? [];
  const newOnly = works.some(({ id, limits }) => id === "messages" && limits.includes("new-only"));
  const helper = newOnly && phone?.online ? waitsForHelper(works) : undefined;
  const [search, setSearch] = useState("");
  const [write, setWrite] = useState<object>();
  const indexed = useMemo(() => (threads.data ?? []).map((thread) => ({ item: thread, indexed: index({ title: threadName(thread), also: [thread.snippet], numbers: [thread.address] }), worth: thread.date })), [threads.data, threadName]);
  const shown = useMemo(() => (search.trim() ? rank(query(search), indexed, 200) : indexed).map(({ item }) => item), [indexed, search]);
  // What is open counts as read, so nothing is until the person opens it, and only on the phone it was opened on.
  const opened = phone ? openedOn(phone.id, rest) : undefined;
  const selected = threads.data?.find(({ id }) => String(id) === opened);
  useEffect(() => {
    if (phone && rest && opened === undefined) go("sms", true);
  }, [phone?.id, rest, opened, go]);
  const { list, row } = useRows(shown.map(({ id }) => String(id)), opened);
  const pane = useRef<HTMLElement>(null);
  const close = () => {
    rowOf(pane.current, opened ?? "")?.focus();
    go("sms", true);
  };
  const phoneId = phone?.id;
  const open = useCallback(
    ({ id }: Thread) => {
      if (phoneId) go(placeOf(phoneId, id), true);
      setWrite({});
    },
    [phoneId, go],
  );
  // Made anew at every drawing, while the rows are not.
  const menu = useRef<RowProps["onMenu"]>(() => {});
  menu.current = (thread, event) => openMenu(event, threadName(thread), [...people([thread.address], thread), "line", { icon: Copy, label: "Copy the last text", run: () => copy(thread.snippet) }]);
  const onMenu = useCallback<RowProps["onMenu"]>((thread, event) => menu.current(thread, event), []);

  if (off && !threads.data?.length) {
    return (
      <div className="page">
        <PageHead title="Messages" />
        <OffPage access={off} />
      </div>
    );
  }
  const split = (rows: ReactNode, side: ReactNode) => (
    <div className="split messages">
      <section className="pane" aria-label="Conversations">
        <PageHead title="Messages" />
        <div className="messages-search">
          <Search value={search} onChange={setSearch} placeholder="Search messages" />
        </div>
        {newOnly && (
          <div className="messages-new">
            <p>Only texts since Orither started on the phone. The older ones show once all of it runs there. {helper && needs(helper)}</p>
            {helper && phone && <TurnOn access={helper} peer={phone.id} />}
          </div>
        )}
        {rows}
      </section>
      <section className="pane" aria-label="Conversation" onKeyDown={selected && onEscape(close)}>
        {side ?? (
          <Empty icon={MessageSquareText} title="Pick a conversation">
            <p>It counts as read once you open it.</p>
          </Empty>
        )}
      </section>
    </div>
  );
  return (
    <div className="page">
      {threads.away && threads.data && (
        <Notice>
          {phone?.device.name} is not connected. These are its messages from {when(threads.at ?? 0)}.
        </Notice>
      )}
      {off && !threads.away && <OffNotice access={off} />}
      <Loaded remote={threads} title="Messages" skeleton={split(threadBones, opened && conversationBones)}>
        {(data) =>
          data.length === 0 ? (
            <>
              <PageHead title="Messages" />
              <Empty title={newOnly ? "No new text messages" : "No text messages"}>
                <p>{newOnly ? `Texts show here as they arrive. The older ones show once all of Orither runs on the phone. ${helper ? needs(helper) : ""}` : "Only SMS and MMS show here. Android keeps RCS chats inside its own Messages app."}</p>
                {helper && phone && <TurnOn access={helper} peer={phone.id} />}
              </Empty>
            </>
          ) : (
            split(
              <nav ref={pane} className="split-list fills" {...list}>
                {shown.map((thread) => (
                  <ThreadRow key={thread.id} thread={thread} name={threadName(thread)} open={thread === selected} tabIndex={row(String(thread.id)).tabIndex} onOpen={open} onMenu={onMenu} />
                ))}
                {shown.length === 0 && <p className="messages-none">No conversation with “{search.trim()}”.</p>}
              </nav>,
              selected && phone && <Conversation key={`${phone.id}/${selected.id}`} phone={phone} thread={selected} write={write} />,
            )
          )
        }
      </Loaded>
    </div>
  );
}

/** Puts an arriving code within one click, whatever else is on screen, and tells the phone what is read here. */
function Ambient() {
  useTellRead();
  const threadName = useThreadName();
  useNotice<{ name: string | null; address: string; body: string }>(
    "sms",
    "received",
    (message) => {
      const code = findCode(message.body);
      if (!code) return;
      announce({
        id: "sms-code",
        icon: KeyRound,
        title: code,
        detail: `Code from ${threadName(message)}`,
        action: { label: "Copy", run: () => void call("clipboard", "copy", { text: code }) },
        lasts: 60_000,
      });
    },
    { everyPhone: true },
  );
  return null;
}

export const messages: Feature = { id: "sms", title: "Messages", icon: MessageSquareText, Page, tab: true, useCount: useTextsUnread, Ambient };
