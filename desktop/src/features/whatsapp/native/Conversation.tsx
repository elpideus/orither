import { ArrowDown, ChevronUp, Copy, Download, Forward, MessageCircle, Pencil, Reply, RotateCw, Search as SearchIcon, SmilePlus, Trash2, X } from "lucide-react";
import { AnimatePresence } from "motion/react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent } from "react";

import { call, useNotice } from "../../../core/link";
import { linkEntries } from "../../../ui/anywhere";
import { foot } from "../../../ui/foot";
import { Button, Empty, IconButton, Loaded, Search } from "../../../ui/kit";
import { closeMenu, moveFocus, onEscape, openMenu, under, type Entry, type Point } from "../../../ui/Menu";
import { Bone, BubbleBones, Skeleton, Words } from "../../../ui/Skeleton";
import { Unread } from "../../../ui/Unread";
import type { Message, NativeChat } from "../client";
import { DELETE_WITHIN, EDIT_WITHIN, attempt, save } from "./act";
import { Bubble } from "./Bubble";
import { Composer, type About } from "./Composer";
import { Details, useAbout } from "./Details";
import { USUAL } from "./emoji";
import { EmojiPicker } from "./EmojiPicker";
import { Face } from "./Face";
import { useFound } from "./found";
import { usePresence, useTyping } from "./live";
import { spelled } from "./mentions";
import { Picker } from "./Picker";
import { rowsOf } from "./rows";
import { TalkProvider, type Talk } from "./talk";
import { day, lastSeen, staying } from "./time";
import type { Menued } from "./useChatMenu";
import { useMessages } from "./useMessages";
import { Viewer } from "./Viewer";

/** This close to the newest message counts as being there. */
const AT_NEWEST = 80;
/** Older messages are fetched before the person gets to the first one here. */
const OLDER_WITHIN = 900;
const FOUND_FOR = 1_600;
/** More than this at once, as after a while without a connection, and they are just there. */
const MOST_COMING = 6;

const viewable = ({ media, deleted }: Message) => !deleted && (media?.kind === "image" || media?.kind === "gif" || (media?.kind === "video" && !media.round));

/** The messages before they are there, and a whole chat before the chats are. */
const bubbles = <BubbleBones row="bubble-row wa-message" bubble="bubble wa-bubble" />;
const messageBones = (
  <Skeleton className="wa-rows" open="up">
    {bubbles}
  </Skeleton>
);
export const conversationBones = (
  <Skeleton className="pane whole">
    <div className="pane-head wa-head">
      <div className="wa-head-who">
        <Bone round width={36} />
        <span>
          <h2>
            <Words wide="9rem" />
          </h2>
          <p>
            <Words wide="6rem" />
          </p>
        </span>
      </div>
    </div>
    <div className="wa-body">
      <div className="conversation wa-conversation">
        <div className="wa-rows">{bubbles}</div>
      </div>
    </div>
  </Skeleton>
);

function Subtitle({ chat, disappears }: { chat: NativeChat; disappears: number }) {
  const typing = useTyping(chat.id);
  const presence = usePresence(chat.id);
  if (typing) {
    const who = chat.kind === "group" ? `${typing.from} is ` : "";
    return <p data-live="true">{typing.state === "recording" ? `${who}recording a voice message…` : `${who}typing…`}</p>;
  }
  const said = chat.kind === "group" ? (chat.members ? `${chat.members} ${chat.members === 1 ? "member" : "members"}` : "Group") : presence?.online ? "online" : presence?.last_seen ? lastSeen(presence.last_seen) : chat.number && chat.number !== chat.title ? chat.number : null;
  const words = [said, disappears ? `messages stay ${staying(disappears)}` : null].filter(Boolean).join(" · ");
  return words ? <p>{words}</p> : null;
}

/** Words looked for in this chat, newest first, and which of the messages with them is shown. */
function FindBar({ chat, onJump, onClose }: { chat: string; onJump: (id: string) => void; onClose: () => void }) {
  const [words, setWords] = useState("");
  const [at, setAt] = useState(0);
  const found = useFound(words, chat);
  const jump = useRef(onJump);
  jump.current = onJump;
  useEffect(() => setAt(0), [found]);
  useEffect(() => {
    if (found?.[at]) jump.current(found[at].id);
  }, [found, at]);
  const step = (by: number) => found?.length && setAt((at + by + found.length) % found.length);
  return (
    <div className="wa-find" onKeyDown={(event) => (event.key === "Enter" ? step(event.shiftKey ? -1 : 1) : onEscape(onClose)(event))}>
      <Search value={words} onChange={setWords} placeholder="Search in this chat" autoFocus />
      <span className="num dim" aria-live="polite">
        {words.trim() && found ? (found.length ? `${at + 1} of ${found.length}` : "Nothing found") : ""}
      </span>
      <IconButton icon={ChevronUp} label="The one before" size={18} disabled={!found?.length} onClick={() => step(1)} />
      <IconButton icon={ArrowDown} label="The one after" size={16} disabled={!found?.length} onClick={() => step(-1)} />
      <IconButton icon={X} label="Close the search" size={16} onClick={onClose} />
    </div>
  );
}

/** The reactions a message's menu offers above the rest, and the way to all of them. */
function Quick({ message, onReact, onAnother }: { message: Message; onReact: (emoji: string) => void; onAnother: () => void }) {
  return (
    <div className="wa-quick" role="group" aria-label="React" onKeyDown={(event) => void moveFocus(event, { next: ["ArrowRight"], back: ["ArrowLeft"] })}>
      {USUAL.map((emoji) => {
        const mine = message.reactions.some((reaction) => reaction.mine && reaction.emoji === emoji);
        return (
          <button
            key={emoji}
            aria-pressed={mine}
            aria-label={emoji}
            onClick={() => {
              closeMenu();
              onReact(mine ? "" : emoji);
            }}
          >
            {emoji}
          </button>
        );
      })}
      <button
        aria-label="Another emoji"
        onClick={() => {
          closeMenu();
          onAnother();
        }}
      >
        <SmilePlus size={18} />
      </button>
    </div>
  );
}

export function Conversation({ chat, front, wanted, onWanted, onPerson, onMenu }: { chat: NativeChat; front: boolean; wanted: string | undefined; onWanted: () => void; onPerson: (id: string) => void; onMenu?: Menued }) {
  const { shown, lines: loading, unread, older, reach, seen } = useMessages(chat.id, chat.unread);
  const [composing, setComposing] = useState<About>(null);
  /** The emoji for one message, the picture shown large, and the message to forward. */
  const [picking, setPicking] = useState<{ message: Message; at: Point; open: boolean }>();
  const [viewing, setViewing] = useState<string>();
  const [forwarding, setForwarding] = useState<{ message: Message; open: boolean }>();
  const [details, setDetails] = useState(false);
  const [finding, setFinding] = useState(false);
  const [about, setAbout] = useAbout(chat.id, `${chat.members}/${details}`);
  const [newest, setNewest] = useState(true);
  const [asked, setAsked] = useState<"no" | "asking" | "none">("no");
  const [body, setBody] = useState<HTMLElement | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  /** Whether it stays at the newest message as more come. */
  const follows = useRef(true);
  const opened = useRef(false);
  const height = useRef(0);
  const paging = useRef(false);
  /** The messages there have been here, and when the newest was: what comes after it has just come. */
  const known = useRef<Set<string> | null>(null);
  const newestAt = useRef(0);

  const lines = shown?.lines;
  const rows = useMemo(() => rowsOf(lines ?? [], unread), [lines, unread]);
  const latest = useRef({ lines, rows, onPerson });
  latest.current = { lines, rows, onPerson };

  // Read while it is in front of the person and at its newest message, as WhatsApp's apps read a chat.
  const read = front && lines !== undefined && newest && (chat.unread > 0 || chat.marked);
  useEffect(() => {
    if (read) void call("whatsapp", "read", { chat: chat.id }).catch(() => {});
  }, [read, chat.unread]);

  // Opens at the first unread message, or the newest; follows the newest while it is there, and stays in place as older ones come above.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element || !lines) return;
    const mark = content.current?.querySelector<HTMLElement>(".wa-unread");
    if (!opened.current && lines.length > 0) {
      opened.current = true;
      element.scrollTop = element.scrollHeight;
      if (mark && !wanted) element.scrollTop = Math.min(element.scrollTop, mark.offsetTop - 56);
      follows.current = element.scrollHeight - element.scrollTop - element.clientHeight < AT_NEWEST;
      setNewest(true);
    } else if (paging.current) {
      element.scrollTop += element.scrollHeight - height.current;
      paging.current = false;
    } else if (follows.current) element.scrollTop = element.scrollHeight;
    height.current = element.scrollHeight;

    // What has just come is drawn coming; what was there when the chat opened, or is older, is not.
    const came = known.current && lines.filter(({ id, at }) => !known.current!.has(id) && at >= newestAt.current);
    if (came && came.length <= MOST_COMING) {
      for (const { id } of came) content.current?.querySelector(`[data-ids~="${CSS.escape(id)}"]`)?.setAttribute("data-new", "");
    }
    known.current ??= new Set();
    for (const { id, at } of lines) {
      known.current.add(id);
      newestAt.current = Math.max(newestAt.current, at);
    }
  }, [rows]);

  // Once drawn, a message off the screen costs nothing, and keeps its size.
  useEffect(() => {
    const frame = requestAnimationFrame(() => requestAnimationFrame(() => content.current?.querySelectorAll<HTMLElement>(":scope > :not([data-drawn])").forEach((row) => (row.dataset.drawn = ""))));
    return () => cancelAnimationFrame(frame);
  }, [rows]);

  // What grows, as a poll's voters or the window's own size, does not push the newest away.
  useEffect(() => {
    const element = scroller.current;
    if (!element || !content.current) return;
    const watching = new ResizeObserver(() => {
      if (follows.current && !paging.current) element.scrollTop = element.scrollHeight;
      height.current = element.scrollHeight;
    });
    watching.observe(element);
    watching.observe(content.current);
    return () => watching.disconnect();
  }, [lines === undefined]);

  const more = useCallback(() => {
    const element = scroller.current;
    if (!element || paging.current) return;
    paging.current = true;
    const from = latest.current.lines;
    void older().then(() => {
      // Nothing came: no drawing follows to put this back.
      if (latest.current.lines === from) paging.current = false;
    });
    height.current = element.scrollHeight;
  }, [older]);

  const scrolled = () => {
    const element = scroller.current;
    if (!element) return;
    const at = element.scrollHeight - element.scrollTop - element.clientHeight < AT_NEWEST;
    follows.current = at;
    setNewest(at);
    if (element.scrollTop < OLDER_WITHIN && shown?.more) more();
  };
  const toNewest = () => {
    follows.current = true;
    seen();
    scroller.current?.scrollTo({ top: scroller.current.scrollHeight, behavior: "smooth" });
  };

  const jump = useCallback(
    async (id: string) => {
      const known = latest.current.lines?.some((line) => line.id === id);
      follows.current = false;
      if (!known) await reach(id);
      requestAnimationFrame(() => {
        const row = content.current?.querySelector<HTMLElement>(`[data-ids~="${CSS.escape(id)}"]`);
        if (!row) return;
        row.scrollIntoView({ block: "center" });
        row.dataset.found = "true";
        setTimeout(() => delete row.dataset.found, FOUND_FOR);
      });
    },
    [reach],
  );
  useEffect(() => {
    if (!wanted || !lines) return;
    void jump(wanted);
    onWanted();
  }, [wanted, lines === undefined]);

  useNotice<{ chat: string; came: number }>("whatsapp", "older", (said) => {
    if (said.chat === chat.id) setAsked(said.came > 0 ? "no" : "none");
  });

  /** Made anew at every drawing, so that the menu is of what the chat is now; `talk` stays the same. */
  const menu = useRef<Talk["menu"]>(() => {});
  const talk = useMemo<Talk>(
    () => ({
      chat: chat.id,
      group: chat.kind === "group",
      jump: (id) => void jump(id),
      open: setViewing,
      reply: (message) => setComposing({ kind: "reply", message }),
      react: (message, emoji) => void attempt("Your reaction was not sent", "react", { chat: chat.id, id: message.id, emoji }),
      menu: (message, where) => menu.current(message, where),
      emoji: (message, at) => setPicking({ message, at, open: true }),
      nextVoice: (id) => {
        const lines = latest.current.lines ?? [];
        const next = lines[lines.findIndex((line) => line.id === id) + 1];
        return next?.media?.kind === "voice" && !next.deleted ? next.id : undefined;
      },
      person: (id) => latest.current.onPerson(id),
    }),
    [chat.id, chat.kind, jump],
  );
  const forward = (message: Message) => setForwarding({ message, open: true });

  const deletions = (message: Message): Entry[] => {
    const remove = (everyone: boolean) => () => void attempt("Not deleted", "delete", { chat: chat.id, id: message.id, everyone });
    const forAll = message.mine && message.state !== "failed" && message.state !== "sending" && Date.now() - message.at < DELETE_WITHIN;
    return [forAll && { icon: Trash2, label: "Delete for everyone", danger: true, run: remove(true) }, { icon: Trash2, label: "Delete for me", danger: true, run: remove(false) }];
  };
  const itemsFor = (message: Message, at: Point): Entry[] => {
    const age = Date.now() - message.at;
    const there = !message.deleted;
    return [
      message.state === "failed" && { icon: RotateCw, label: "Send again", run: () => void attempt("Not sent", "again", { chat: chat.id, id: message.id }) },
      there && { icon: Reply, label: "Reply", run: () => talk.reply(message) },
      there && message.text !== "" && { icon: Copy, label: "Copy", run: () => void call("clipboard", "copy", { text: spelled(message.text, message.mentions).text }) },
      there && { icon: Forward, label: "Forward", run: () => forward(message) },
      there && message.media !== null && !["location", "contact", "poll"].includes(message.media.kind) && { icon: Download, label: "Save", run: () => void save(chat.id, message.id) },
      there && message.mine && age < EDIT_WITHIN && message.text !== "" && message.state !== "failed" && { icon: Pencil, label: "Edit", run: () => setComposing({ kind: "edit", message }) },
      "line",
      // Once the first menu is gone, so that the second gives the focus back where the first would have.
      { icon: Trash2, label: "Delete…", danger: true, run: () => void setTimeout(() => openMenu(at, "Delete this message", deletions(message))) },
    ];
  };
  menu.current = (message, where) => {
    const pressed = where instanceof Element ? null : (where as MouseEvent);
    const at = pressed ? { x: pressed.clientX, y: pressed.clientY } : under(where as Element);
    const link = (pressed?.target as Element | undefined)?.closest("a[href]")?.getAttribute("href");
    openMenu(
      where,
      "This message",
      [...(link ? linkEntries(link) : []), "line", ...itemsFor(message, at)],
      !message.deleted && !message.waiting && <Quick message={message} onReact={(emoji) => talk.react(message, emoji)} onAnother={() => talk.emoji(message, at)} />,
    );
  };

  return (
    <TalkProvider value={talk}>
      <header className="pane-head wa-head" onContextMenu={onMenu && ((event) => onMenu(chat, event))}>
        <button className="wa-head-who" onClick={() => setDetails(!details)} aria-expanded={details} title="Details">
          <Face id={chat.id} name={chat.title} group={chat.kind === "group"} size={36} />
          <span>
            <h2 dir="auto">{chat.title}</h2>
            <Subtitle chat={chat} disappears={about?.disappears ?? 0} />
          </span>
        </button>
        <IconButton icon={SearchIcon} label="Search in this chat" active={finding} onClick={() => setFinding(!finding)} />
      </header>
      {finding && <FindBar chat={chat.id} onJump={talk.jump} onClose={() => setFinding(false)} />}
      <div className="wa-body" ref={setBody}>
        <div className="conversation wa-conversation" ref={scroller} onScroll={scrolled} tabIndex={-1}>
          <Loaded remote={loading} skeleton={messageBones}>
            {(lines) =>
              lines.length === 0 ? (
                <Empty icon={MessageCircle} title="No messages here yet">
                  <p>What you write to each other from now on shows here.</p>
                </Empty>
              ) : (
                <div className="wa-rows" ref={content}>
                  {!shown?.more && (
                    <div className="wa-start">
                      {asked === "none" ? (
                        <p>Your phone has nothing older, or is not connected.</p>
                      ) : (
                        <Button
                          kind="quiet"
                          disabled={asked === "asking"}
                          onClick={async () => {
                            setAsked("asking");
                            if (!(await attempt("Your phone was not asked", "older", { chat: chat.id }))) setAsked("no");
                          }}
                        >
                          {asked === "asking" ? "Asking your phone…" : "Get older messages from your phone"}
                        </Button>
                      )}
                    </div>
                  )}
                  {rows.map((row) => {
                    switch (row.kind) {
                      case "day":
                        return (
                          <p key={row.key} className="bubble-time wa-day">
                            {day(row.at)}
                          </p>
                        );
                      case "unread":
                        return (
                          <p key={row.key} className="wa-unread">
                            <span>{row.count === 1 ? "1 unread message" : `${row.count} unread messages`}</span>
                          </p>
                        );
                      case "message":
                        return <Bubble key={row.key} messages={[row.message]} first={row.first} />;
                      case "album":
                        return <Bubble key={row.key} messages={row.messages} first={row.first} />;
                    }
                  })}
                </div>
              )
            }
          </Loaded>
        </div>
        {!newest && lines && lines.length > 0 && (
          <button className="wa-to-newest" aria-label={chat.unread ? `${chat.unread} new messages. Go to the newest` : "Go to the newest message"} onClick={toNewest}>
            <ArrowDown size={18} />
            <Unread count={chat.unread} />
          </button>
        )}
        <AnimatePresence>
          {details && (
            <Details
              key="details"
              chat={chat}
              about={about}
              onAbout={setAbout}
              onPerson={(id) => {
                setDetails(false);
                onPerson(id);
              }}
              onClose={() => setDetails(false)}
            />
          )}
        </AnimatePresence>
      </div>
      {about?.quiet ? (
        <p ref={foot} className="wa-composer wa-only-admins">Only the group's admins can write here</p>
      ) : (
        <Composer
          chat={chat}
          people={about?.people ?? []}
          about={composing}
          over={body}
          onAbout={setComposing}
          onSent={() => {
            follows.current = true;
            seen();
            if (scroller.current) scroller.current.scrollTop = scroller.current.scrollHeight;
          }}
        />
      )}
      {picking && <EmojiPicker open={picking.open} anchor={picking.at} one onPick={(emoji) => talk.react(picking.message, emoji)} onClose={() => setPicking((picking) => picking && { ...picking, open: false })} />}
      <AnimatePresence>
        {viewing !== undefined && lines && (
          <Viewer
            key="viewer"
            messages={lines.filter(viewable)}
            id={viewing}
            onMove={setViewing}
            onClose={() => setViewing(undefined)}
            onReply={(message) => {
              setViewing(undefined);
              talk.reply(message);
            }}
            onForward={forward}
          />
        )}
      </AnimatePresence>
      {forwarding && (
        <Picker
          open={forwarding.open}
          title="Forward to"
          several
          onClose={() => setForwarding((forwarding) => forwarding && { ...forwarding, open: false })}
          onPick={(to) => {
            setForwarding({ ...forwarding, open: false });
            void attempt("Not forwarded", "forward", { chat: chat.id, id: forwarding.message.id, to });
          }}
        />
      )}
    </TalkProvider>
  );
}
