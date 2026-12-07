import { open as pickFile } from "@tauri-apps/plugin-dialog";
import {
  Archive,
  ArrowLeft,
  Ban,
  BellOff,
  Camera,
  ChartBar,
  Check,
  CheckCheck,
  Contact,
  Download,
  FileText,
  Forward,
  MapPin,
  MessageCircle,
  Mic,
  Paperclip,
  Pause,
  Pin,
  Play,
  Reply,
  SendHorizontal,
  Sticker,
  Video,
  X,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type FormEvent, type KeyboardEvent } from "react";

import { announce } from "../../core/island";
import { call } from "../../core/link";
import { Avatar, Button, Empty, IconButton, Search, bytes, clock, when } from "../../ui/kit";
import {
  NOT_AFFILIATED,
  carried,
  fileOf,
  pictureOf,
  useMessages,
  usePictureVersions,
  useNativeChats,
  useTyping,
  useWantedChat,
  type Client,
  type Last,
  type Media,
  type Message,
  type NativeChat,
  type Tick,
} from "./client";
import { formatted } from "./format";
import { LinkPage } from "./Link";
import "./native.css";

const KINDS: Partial<Record<Media["kind"], LucideIcon>> = {
  image: Camera,
  video: Video,
  gif: Video,
  voice: Mic,
  audio: Mic,
  document: FileText,
  sticker: Sticker,
  location: MapPin,
  contact: Contact,
  poll: ChartBar,
};

function Ticks({ state }: { state: Tick | null }) {
  if (!state) return null;
  const Icon = state === "sent" ? Check : CheckCheck;
  const label = { sent: "Sent", delivered: "Delivered", read: "Read", played: "Played" }[state];
  return <Icon className="wa-ticks" data-state={state} size={15} aria-label={label} />;
}

/** A chat's newest message, as the list shows it. */
function Preview({ chat, last }: { chat: NativeChat; last: Last | null }) {
  if (!last) return <span className="wa-preview-text" />;
  const Icon = last.kind ? KINDS[last.kind] : undefined;
  return (
    <span className="wa-preview-text">
      {last.mine && <Ticks state={last.state} />}
      {chat.kind === "group" && !last.mine && !last.deleted && <span className="wa-preview-from">{last.from}: </span>}
      {last.deleted ? (
        <>
          <Ban size={14} />
          <em>This message was deleted</em>
        </>
      ) : (
        <>
          {Icon && <Icon size={14} />}
          {last.text ? formatted(last.text.split("\n")[0]) : carried(last.kind, last.name)}
        </>
      )}
    </span>
  );
}

function ChatRow({ chat, selected, version, onOpen }: { chat: NativeChat; selected: boolean; version: number; onOpen: () => void }) {
  const waiting = chat.unread > 0 || chat.marked;
  return (
    <button className="row wa-chat-row" data-selected={selected} data-unread={waiting} onClick={onOpen}>
      <Avatar name={chat.title} src={pictureOf(chat.id, version)} />
      <strong>{chat.title}</strong>
      {chat.at > 0 && <time data-unread={waiting && !chat.muted}>{when(chat.at)}</time>}
      <p className="wa-preview">
        <Preview chat={chat} last={chat.last} />
        <span className="wa-marks">
          {chat.muted && <BellOff size={14} aria-label="Muted" />}
          {chat.pinned && <Pin size={14} aria-label="Pinned" />}
          {chat.unread > 0 ? (
            <span className="whatsapp-unread num" data-muted={chat.muted}>
              {chat.unread}
            </span>
          ) : (
            chat.marked && <span className="whatsapp-unread wa-dot" aria-label="Marked unread" />
          )}
        </span>
      </p>
    </button>
  );
}

/** Whether the window is in front of the person: shown and focused. */
function useFront(): boolean {
  const seen = () => document.visibilityState === "visible" && document.hasFocus();
  const [front, setFront] = useState(seen);
  useEffect(() => {
    const update = () => setFront(seen());
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  return front;
}

const dayFormat = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });

function day(milliseconds: number): string {
  const date = new Date(milliseconds);
  const today = new Date();
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (date.toDateString() === today.toDateString()) return "Today";
  if (date.toDateString() === yesterday.toDateString()) return "Yesterday";
  return dayFormat.format(date);
}

const timeFormat = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

function thumbOf(media: Media): string | undefined {
  return media.thumb ? `data:image/jpeg;base64,${media.thumb}` : undefined;
}

/** Saves a message's file in Downloads. */
function save(chat: string, id: string) {
  call("whatsapp", "save", { chat, id }).catch((error: string) =>
    announce({ id: `whatsapp-save-${id}`, icon: Download, title: "Not saved", detail: String(error), tone: "problem", lasts: 6_000 }),
  );
}

function Picture({ chat, message, media, onOpen }: { chat: string; message: Message; media: Media; onOpen: (src: string) => void }) {
  const [loaded, setLoaded] = useState(false);
  const [broken, setBroken] = useState(false);
  const src = fileOf(chat, message.id);
  const width = media.width && media.height ? Math.min(320, media.width) : 280;
  const ratio = media.width && media.height ? `${media.width} / ${media.height}` : "4 / 3";
  return (
    <button className="wa-picture" style={{ width, aspectRatio: ratio, backgroundImage: thumbOf(media) && `url(${thumbOf(media)})` }} onClick={() => onOpen(src)} aria-label="Open the photo">
      {!broken && <img src={src} alt="" data-loaded={loaded} onLoad={() => setLoaded(true)} onError={() => setBroken(true)} />}
    </button>
  );
}

/** A voice message or a sound: played here, moved through, at its own length. */
function Voice({ chat, message, media }: { chat: string; message: Message; media: Media }) {
  const audio = useRef<HTMLAudioElement>(null);
  const [playing, setPlaying] = useState(false);
  const [at, setAt] = useState(0);
  const [length, setLength] = useState(media.seconds ?? 0);
  const [failed, setFailed] = useState(false);
  const toggle = () => {
    const element = audio.current;
    if (!element) return;
    if (element.paused) void element.play().catch(() => setFailed(true));
    else element.pause();
  };
  return (
    <div className="wa-voice" data-mine={message.mine}>
      <audio
        ref={audio}
        preload="none"
        src={fileOf(chat, message.id)}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => {
          setPlaying(false);
          setAt(0);
        }}
        onTimeUpdate={(event) => setAt(event.currentTarget.currentTime)}
        onLoadedMetadata={(event) => Number.isFinite(event.currentTarget.duration) && setLength(event.currentTarget.duration)}
        onError={() => setFailed(true)}
      />
      <IconButton icon={playing ? Pause : Play} label={playing ? "Pause" : "Play"} onClick={toggle} disabled={failed} />
      <input
        className="wa-voice-bar"
        type="range"
        min={0}
        max={Math.max(length, 1)}
        step={0.1}
        value={at}
        aria-label="Where in the message"
        style={{ "--done": `${(at / Math.max(length, 1)) * 100}%` } as CSSProperties}
        onChange={(event) => {
          const element = audio.current;
          if (element) element.currentTime = Number(event.target.value);
          setAt(Number(event.target.value));
        }}
      />
      <span className="wa-voice-time num">{failed ? "Couldn't load" : clock(playing || at > 0 ? at : length)}</span>
      {media.kind === "voice" ? <Mic size={15} className="wa-voice-mark" /> : null}
    </div>
  );
}

function MediaView({ chat, message, onPicture }: { chat: string; message: Message; onPicture: (src: string) => void }) {
  const media = message.media!;
  switch (media.kind) {
    case "image":
      return <Picture chat={chat} message={message} media={media} onOpen={onPicture} />;
    case "sticker":
      return <img className="wa-sticker" src={fileOf(chat, message.id)} alt="Sticker" />;
    case "voice":
    case "audio":
      return <Voice chat={chat} message={message} media={media} />;
    case "video":
    case "gif":
      return (
        <video
          className="wa-video"
          controls={media.kind === "video"}
          autoPlay={media.kind === "gif"}
          loop={media.kind === "gif"}
          muted={media.kind === "gif"}
          preload="none"
          poster={thumbOf(media)}
          src={fileOf(chat, message.id)}
          style={{ aspectRatio: media.width && media.height ? `${media.width} / ${media.height}` : "16 / 9" }}
        />
      );
    case "document":
      return (
        <button className="wa-document" onClick={() => save(chat, message.id)} title="Save in Downloads">
          <FileText size={22} />
          <span>
            <strong>{media.name || "Document"}</strong>
            <small className="num">{[media.pages ? `${media.pages} pages` : null, media.size ? bytes(media.size) : null].filter(Boolean).join(" · ")}</small>
          </span>
          <Download size={16} />
        </button>
      );
    default: {
      const Icon = KINDS[media.kind] ?? FileText;
      const words = media.kind === "poll" ? media.question : media.kind === "location" ? media.address : null;
      return (
        <span className="wa-other">
          <Icon size={16} />
          {words || carried(media.kind)}
          {media.kind === "poll" && media.answers && <span className="dim"> · open it on your phone to vote</span>}
        </span>
      );
    }
  }
}

function Bubble({
  chat,
  group,
  message,
  first,
  onReply,
  onQuote,
  onPicture,
}: {
  chat: string;
  group: boolean;
  message: Message;
  first: boolean;
  onReply: () => void;
  onQuote: (id: string) => void;
  onPicture: (src: string) => void;
}) {
  const kind = message.media?.kind;
  const bare = kind === "sticker" && !message.quote && !message.text;
  const reactions = useMemo(() => {
    const counted = new Map<string, { count: number; mine: boolean }>();
    for (const { emoji, mine } of message.reactions) {
      const kept = counted.get(emoji) ?? { count: 0, mine: false };
      counted.set(emoji, { count: kept.count + 1, mine: kept.mine || mine });
    }
    return [...counted];
  }, [message.reactions]);
  return (
    <div className="bubble-row wa-message" data-mine={message.mine} data-first={first} id={`wa-${message.id}`}>
      <div className="wa-message-line">
        <div className="bubble wa-bubble" data-mine={message.mine} data-kind={kind} data-bare={bare} data-deleted={message.deleted}>
          {group && !message.mine && first && <span className="wa-from">{message.from}</span>}
          {message.forwarded && (
            <span className="wa-forwarded">
              <Forward size={13} />
              Forwarded
            </span>
          )}
          {message.quote && (
            <button className="wa-quote" onClick={() => onQuote(message.quote!.id)}>
              <strong>{message.quote.from}</strong>
              <span>{message.quote.text || carried(message.quote.kind)}</span>
            </button>
          )}
          {message.deleted ? (
            <em className="wa-deleted">
              <Ban size={14} />
              This message was deleted
            </em>
          ) : (
            <>
              {message.media && <MediaView chat={chat} message={message} onPicture={onPicture} />}
              {message.text && <span className="wa-text">{formatted(message.text)}</span>}
            </>
          )}
          <span className="wa-meta num">
            {message.edited && "Edited · "}
            {timeFormat.format(new Date(message.at))}
            {message.mine && <Ticks state={message.state} />}
          </span>
        </div>
        {!message.deleted && <IconButton icon={Reply} label="Reply" size={16} onClick={onReply} />}
      </div>
      {reactions.length > 0 && (
        <span className="wa-reactions" aria-label="Reactions">
          {reactions.map(([emoji, { count, mine }]) => (
            <span key={emoji} data-mine={mine}>
              {emoji}
              {count > 1 && <small className="num">{count}</small>}
            </span>
          ))}
        </span>
      )}
    </div>
  );
}

/** The photo, large, over the conversation. */
function Lightbox({ src, onClose, onSave }: { src: string; onClose: () => void; onSave: () => void }) {
  useEffect(() => {
    const close = (event: globalThis.KeyboardEvent) => event.key === "Escape" && onClose();
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [onClose]);
  return (
    <div className="wa-lightbox" role="dialog" aria-label="Photo" onClick={onClose}>
      <img src={src} alt="" onClick={(event) => event.stopPropagation()} />
      <div className="wa-lightbox-actions" onClick={(event) => event.stopPropagation()}>
        <Button onClick={onSave}>
          <Download size={15} />
          Save
        </Button>
        <IconButton icon={X} label="Close" onClick={onClose} />
      </div>
    </div>
  );
}

function Composer({ chat, replying, onCancelReply, onSent }: { chat: NativeChat; replying: Message | null; onCancelReply: () => void; onSent: () => void }) {
  const [text, setText] = useState("");
  const [file, setFile] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => box.current?.focus(), [chat.id, replying]);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight, 160)}px`;
  }, [text]);
  const ready = !sending && (text.trim() !== "" || file !== null);
  const send = async (event?: FormEvent) => {
    event?.preventDefault();
    if (!ready) return;
    setSending(true);
    try {
      await call("whatsapp", "send", { chat: chat.id, text, quote: replying?.id, file });
      setText("");
      setFile(null);
      onSent();
    } catch (error) {
      announce({ id: "whatsapp-send", icon: MessageCircle, title: "Not sent", detail: String(error), tone: "problem", lasts: 8_000 });
    } finally {
      setSending(false);
    }
  };
  const keys = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      void send();
    }
    if (event.key === "Escape" && replying) onCancelReply();
  };
  const attach = async () => {
    const picked = await pickFile({ multiple: false, directory: false, title: "Send a file" }).catch(() => null);
    if (typeof picked === "string") setFile(picked);
    box.current?.focus();
  };
  const name = file?.split(/[\\/]/).pop();
  return (
    <form className="wa-composer" onSubmit={(event) => void send(event)}>
      {replying && (
        <div className="wa-composer-note">
          <Reply size={16} />
          <span>
            <strong>{replying.mine ? "You" : replying.from}</strong>
            <span>{replying.text || carried(replying.media?.kind, replying.media?.name)}</span>
          </span>
          <IconButton icon={X} label="Don't reply" size={16} onClick={onCancelReply} />
        </div>
      )}
      {file && (
        <div className="wa-composer-note">
          <Paperclip size={16} />
          <span>
            <strong>{name}</strong>
            <span>Words you type go with it</span>
          </span>
          <IconButton icon={X} label="Leave the file out" size={16} onClick={() => setFile(null)} />
        </div>
      )}
      <div className="wa-composer-row">
        <IconButton icon={Paperclip} label="Send a file" onClick={() => void attach()} />
        <textarea ref={box} className="field wa-box" rows={1} placeholder="Message" value={text} spellCheck onChange={(event) => setText(event.target.value)} onKeyDown={keys} />
        <button className="icon-button wa-send" type="submit" aria-label="Send" title="Send" disabled={!ready}>
          <SendHorizontal size={18} />
        </button>
      </div>
    </form>
  );
}

function Conversation({ chat, client, version }: { chat: NativeChat; client: Client; version: number }) {
  const { messages, loadOlder, more } = useMessages(chat.id);
  const typing = useTyping(chat.id);
  const front = useFront();
  const [replying, setReplying] = useState<Message | null>(null);
  const [picture, setPicture] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const bottom = useRef(true);
  const height = useRef(0);

  // Read while it is in front of the person, as WhatsApp's apps read a chat.
  useEffect(() => void call("whatsapp", "viewing", front ? { chat: chat.id } : {}).catch(() => {}), [front, chat.id]);
  useEffect(() => () => void call("whatsapp", "viewing", {}).catch(() => {}), []);
  useEffect(() => {
    if (front && (chat.unread > 0 || chat.marked)) void call("whatsapp", "read", { chat: chat.id }).catch(() => {});
  }, [front, chat.id, chat.unread, chat.marked, messages?.length]);

  // Stays at the newest while it is there, and in place when older ones come above.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    if (bottom.current) element.scrollTop = element.scrollHeight;
    else if (element.scrollHeight > height.current && element.scrollTop < 40) element.scrollTop += element.scrollHeight - height.current;
    height.current = element.scrollHeight;
  }, [messages]);

  const scrolled = () => {
    const element = scroller.current;
    if (!element) return;
    bottom.current = element.scrollHeight - element.scrollTop - element.clientHeight < 60;
    if (element.scrollTop < 120 && more) void loadOlder();
  };

  const toQuote = (id: string) => {
    const element = document.getElementById(`wa-${id}`);
    if (!element) return;
    element.scrollIntoView({ block: "center", behavior: "smooth" });
    element.dataset.found = "true";
    setTimeout(() => delete element.dataset.found, 1_400);
  };

  const subtitle = typing
    ? typing === "recording"
      ? "recording a voice message…"
      : "typing…"
    : chat.kind === "group"
      ? chat.members > 0
        ? `${chat.members} members`
        : "Group"
      : (chat.number ?? "");

  return (
    <>
      <div className="pane-head wa-head">
        <Avatar name={chat.title} src={pictureOf(chat.id, version)} size={34} />
        <div className="wa-head-words">
          <h2 className="selectable">{chat.title}</h2>
          {subtitle && (
            <p className="selectable" data-typing={Boolean(typing)}>
              {subtitle}
            </p>
          )}
        </div>
        {client.state !== "online" && <span className="settings-state">{client.state === "connecting" ? "Connecting…" : "Offline"}</span>}
      </div>
      <div className="conversation wa-conversation selectable" ref={scroller} onScroll={scrolled}>
        {messages === undefined ? (
          <div className="empty">
            <span className="waiting" aria-label="Loading" />
          </div>
        ) : messages.length === 0 ? (
          <Empty icon={MessageCircle} title="No messages here yet">
            <p>WhatsApp sends a chat's history once, when Orither links. What comes after shows here.</p>
          </Empty>
        ) : (
          messages.map((message, index) => {
            const earlier = messages[index - 1];
            const newDay = !earlier || day(earlier.at) !== day(message.at);
            const first = newDay || !earlier || earlier.mine !== message.mine || earlier.from_id !== message.from_id || message.at - earlier.at > 10 * 60_000;
            return (
              <div key={message.id} className="wa-slot">
                {newDay && <p className="bubble-time wa-day">{day(message.at)}</p>}
                <Bubble
                  chat={chat.id}
                  group={chat.kind === "group"}
                  message={message}
                  first={first}
                  onReply={() => setReplying(message)}
                  onQuote={toQuote}
                  onPicture={setPicture}
                />
              </div>
            );
          })
        )}
      </div>
      <Composer chat={chat} replying={replying} onCancelReply={() => setReplying(null)} onSent={() => {
        setReplying(null);
        bottom.current = true;
      }} />
      {picture && (
        <Lightbox
          src={picture}
          onClose={() => setPicture(null)}
          onSave={() => {
            const id = messages?.find((message) => fileOf(chat.id, message.id) === picture)?.id;
            if (id) save(chat.id, id);
          }}
        />
      )}
    </>
  );
}

function Chats({ client }: { client: Client }) {
  const chats = useNativeChats();
  const versions = usePictureVersions();
  const [wanted, done] = useWantedChat();
  const [open, setOpen] = useState<string | null>(null);
  const [archive, setArchive] = useState(false);
  const [search, setSearch] = useState("");

  useEffect(() => {
    if (!wanted || !chats) return;
    const found = chats.find(({ id }) => id === wanted);
    if (found) {
      setOpen(found.id);
      setArchive(found.archived);
      setSearch("");
    }
    done();
  }, [wanted, chats, done]);

  const words = search.trim().toLowerCase();
  const shown = useMemo(
    () =>
      chats?.filter((chat) =>
        words ? chat.title.toLowerCase().includes(words) || chat.last?.text.toLowerCase().includes(words) || chat.number?.includes(words) : chat.archived === archive,
      ),
    [chats, archive, words],
  );
  const archived = chats?.filter(({ archived }) => archived) ?? [];
  const archivedWaiting = archived.filter(({ unread, marked, muted }) => (unread > 0 || marked) && !muted).length;
  const selected = chats?.find(({ id }) => id === open);

  return (
    <div className="split wa">
      <section className="pane wa-list">
        <div className="pane-head messages-search">
          <Search value={search} onChange={setSearch} placeholder="Search chats" />
        </div>
        {client.state !== "online" && (
          <p className="wa-connection" data-state={client.state}>
            {client.state === "connecting" ? "Connecting to WhatsApp…" : (client.error ?? "Not connected to WhatsApp")}
          </p>
        )}
        <nav className="split-list" aria-label="Chats">
          {!words &&
            (archive ? (
              <button className="row wa-folder" onClick={() => setArchive(false)}>
                <ArrowLeft size={18} />
                <strong>Archived</strong>
              </button>
            ) : (
              archived.length > 0 && (
                <button className="row wa-folder" onClick={() => setArchive(true)}>
                  <Archive size={18} />
                  <strong>Archived</strong>
                  {archivedWaiting > 0 && <span className="whatsapp-unread num">{archivedWaiting}</span>}
                </button>
              )
            ))}
          {chats === undefined ? (
            <div className="empty">
              <span className="waiting" aria-label="Loading" />
            </div>
          ) : shown?.length === 0 ? (
            <Empty title={words ? "No chat matches" : archive ? "Nothing archived" : "No chats yet"}>
              {!words && !archive && <p>Your chats come from your phone in a minute or two, the first time.</p>}
            </Empty>
          ) : (
            shown?.map((chat) => <ChatRow key={chat.id} chat={chat} selected={chat.id === open} version={versions[chat.id] ?? 0} onOpen={() => setOpen(chat.id)} />)
          )}
        </nav>
      </section>
      <section className="pane wa-chat">
        {selected ? (
          <Conversation key={selected.id} chat={selected} client={client} version={versions[selected.id] ?? 0} />
        ) : (
          <Empty icon={MessageCircle} title="Pick a chat">
            <p>Chats you open here are read on your phone too.</p>
            <p className="whatsapp-note">{NOT_AFFILIATED}</p>
          </Empty>
        )}
      </section>
    </div>
  );
}

/** The WhatsApp page while Orither's own client is chosen. */
export function NativePage({ client }: { client: Client }) {
  return client.linked ? <Chats client={client} /> : <LinkPage client={client} />;
}
