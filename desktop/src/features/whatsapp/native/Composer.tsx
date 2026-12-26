import { Mic, Paperclip, Pencil, Reply, SendHorizontal, Smile, X } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent, type FormEvent, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";

import { call } from "../../../core/link";
import { foot } from "../../../ui/foot";
import { IconButton } from "../../../ui/kit";
import { useWriting } from "../../../ui/useWriting";
import type { Message, NativeChat } from "../client";
import { asked, attempt } from "./act";
import { Attachments } from "./Attachments";
import { EmojiPicker } from "./EmojiPicker";
import { Face } from "./Face";
import type { Attached } from "./files";
import { toSend, useDropped, useGoing } from "./going";
import { meant, named, naming, spelled, type Person } from "./mentions";
import { QuoteWords } from "./Bubble";
import { Recording } from "./Recording";

const TALLEST = 168;
/** WhatsApp forgets that someone types after a while: it is said again before. */
const TYPING_AGAIN = 4_000;
const TYPING_ENDS = 3_000;
const DRAFT_KEPT = 500;
const OFFERED = 6;

/** What the box is for besides a new message: an answer, or new words for one sent. */
export type About = { kind: "reply" | "edit"; message: Message } | null;

function useTypingSaid(chat: string) {
  const said = useRef(0);
  const ends = useRef<ReturnType<typeof setTimeout>>(undefined);
  const say = (state: string) => void call("whatsapp", "typing", { chat, state }).catch(() => {});
  const stop = useCallback(() => {
    clearTimeout(ends.current);
    if (said.current) say("paused");
    said.current = 0;
  }, [chat]);
  useEffect(() => stop, [stop]);
  const type = () => {
    if (Date.now() - said.current > TYPING_AGAIN) {
      said.current = Date.now();
      say("typing");
    }
    clearTimeout(ends.current);
    ends.current = setTimeout(stop, TYPING_ENDS);
  };
  return { type, stop };
}

/** Keeps what was typed and not sent, on this computer, so that it is there when the chat is opened again. */
function useDraft(chat: string, text: string, on: boolean) {
  const kept = useRef(text);
  const latest = useRef(text);
  if (on) latest.current = text;
  const keep = useCallback(() => {
    if (latest.current === kept.current) return;
    kept.current = latest.current;
    void call("whatsapp", "draft", { chat, text: latest.current }).catch(() => {});
  }, [chat]);
  useEffect(() => {
    const timer = setTimeout(keep, DRAFT_KEPT);
    return () => clearTimeout(timer);
  }, [text, keep]);
  useEffect(() => keep, [keep]);
}

/** Where a message is written, or spoken, and files are added. */
export function Composer({ chat, people, about, over, onAbout, onSent }: { chat: NativeChat; people: Person[]; about: About; over: HTMLElement | null; onAbout: (about: About) => void; onSent: () => void }) {
  const [text, setText] = useState(chat.draft);
  const [selected, setSelected] = useState(0);
  const [emoji, setEmoji] = useState(false);
  const smile = useRef<HTMLButtonElement>(null);
  const [recording, setRecording] = useState(false);
  const [sending, setSending] = useState(false);
  const [offer, setOffer] = useState<{ letters: string; at: number } | null>(null);
  const chosen = useRef(new Map<string, string>());
  const [box, writing] = useWriting();
  const before = useRef("");
  const going = useGoing();
  const typing = useTypingSaid(chat.id);
  const editing = about?.kind === "edit" ? about.message : null;
  const withFiles = going.files.length > 0;
  const open = withFiles || going.busy;
  const shown = withFiles ? (going.files[selected]?.caption ?? "") : text;
  useDraft(chat.id, text, !editing);

  const dropping = useDropped(going.drop);
  useEffect(() => box.current?.focus(), [about, open, recording]);
  useEffect(() => {
    if (!editing) return;
    before.current = text;
    const now = spelled(editing.text, editing.mentions);
    chosen.current = now.chosen;
    setText(now.text);
    return () => setText(before.current);
  }, [editing?.id]);
  // The words typed before a file was added go with it, as in WhatsApp.
  useEffect(() => {
    if (!withFiles) return setSelected(0);
    if (!text) return;
    going.change(0, { caption: text });
    setText("");
  }, [withFiles]);
  useEffect(() => setSelected((at) => Math.min(at, Math.max(0, going.files.length - 1))), [going.files.length]);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight + 2, TALLEST)}px`;
  }, [shown, recording]);

  const offered = offer && chat.kind === "group" && !withFiles ? meant(people, offer.letters).slice(0, OFFERED) : [];
  const write = (next: string) => {
    if (withFiles) return going.change(selected, { caption: next });
    setText(next);
    if (next && !editing) typing.type();
    const letters = naming(next, box.current?.selectionStart ?? next.length);
    setOffer(letters === null ? null : { letters, at: 0 });
  };
  /** Puts something where the cursor is, in place of what is selected or of the last `back` letters. */
  const insert = (words: string, back = 0) => {
    const element = box.current;
    const start = (element?.selectionStart ?? shown.length) - back;
    const next = shown.slice(0, start) + words + shown.slice(element?.selectionEnd ?? shown.length);
    write(next);
    requestAnimationFrame(() => element?.setSelectionRange(start + words.length, start + words.length));
  };
  const name = (person: Person) => {
    chosen.current.set(person.name, person.id);
    insert(`@${person.name} `, (offer?.letters.length ?? 0) + 1);
    setOffer(null);
    box.current?.focus();
  };

  const ready = !sending && !going.busy && (withFiles || text.trim() !== "");
  const send = async (event?: FormEvent) => {
    event?.preventDefault();
    if (!ready) return;
    typing.stop();
    const words = text;
    if (editing) {
      const next = named(words, chosen.current).text;
      if (next.trim() === editing.text.trim()) return onAbout(null);
      setSending(true);
      const done = await attempt("Not changed", "edit", { chat: chat.id, id: editing.id, text: next });
      setSending(false);
      return done && onAbout(null);
    }
    const quote = about?.message.id;
    if (withFiles) {
      setSending(true);
      const sent = await attempt("Not sent", "send", { chat: chat.id, quote, files: going.files.map(toSend) });
      setSending(false);
      if (!sent) return;
      going.clear();
    } else {
      // It shows as being sent at once, and the box is free for the next.
      setText("");
      if (!(await attempt("Not sent", "send", { chat: chat.id, quote, ...named(words, chosen.current) }))) return setText((now) => now || words);
      chosen.current.clear();
    }
    onAbout(null);
    onSent();
  };
  const recorded = async (voice: Attached | null) => {
    setRecording(false);
    if (!voice) return;
    if (await asked("Not sent", "send", { chat: chat.id, quote: about?.message.id, files: [{ token: voice.token }] })) {
      onAbout(null);
      onSent();
    }
  };
  const record = async () => {
    if (await attempt("The microphone could not be used", "record", { what: "start" })) setRecording(true);
  };

  const keys = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (offer && offered.length > 0) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        return setOffer({ ...offer, at: (offer.at + (event.key === "ArrowDown" ? 1 : offered.length - 1)) % offered.length });
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        return name(offered[offer.at] ?? offered[0]);
      }
      if (event.key === "Escape") {
        event.preventDefault();
        return setOffer(null);
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void send();
    }
    if (event.key === "Escape" && (open || about)) {
      event.preventDefault();
      if (open) going.clear();
      else onAbout(null);
    }
  };
  const paste = (event: ClipboardEvent) => {
    const files = [...event.clipboardData.files];
    if (files.length === 0 || editing) return;
    event.preventDefault();
    void going.paste(files);
  };

  return (
    <form ref={foot} className="wa-composer" onSubmit={(event) => void send(event)}>
      {open &&
        over &&
        createPortal(
          <Attachments
            files={going.files}
            selected={selected}
            busy={going.busy}
            onSelect={setSelected}
            onAdd={() => void going.choose()}
            onRemove={going.remove}
            onAsFile={(asFile) => going.files.forEach(({ preview }, at) => preview && going.change(at, { asFile }))}
            onClose={going.clear}
          />,
          over,
        )}
      {dropping && over && createPortal(<p className="wa-drop">Let go to send to {chat.title}</p>, over)}
      {offered.length > 0 && (
        <ul className="wa-offer" role="listbox" aria-label="People to name">
          {offered.map((person, index) => (
            <li key={person.id} role="option" aria-selected={index === offer?.at} onPointerDown={(event) => event.preventDefault()} onClick={() => name(person)}>
              <Face id={person.id} name={person.name} size={26} />
              {person.name}
            </li>
          ))}
        </ul>
      )}
      {about && (
        <div className="wa-about">
          {about.kind === "edit" ? <Pencil size={16} /> : <Reply size={16} />}
          <div className="wa-quote">
            <QuoteWords quote={{ from: about.kind === "edit" ? "Change your message" : about.message.mine ? "You" : about.message.from, text: about.message.text, kind: about.message.media?.kind ?? null, thumb: about.message.media?.thumb ?? null }} />
          </div>
          <IconButton icon={X} type="button" label={about.kind === "edit" ? "Leave it as it was" : "Don't reply"} size={16} onClick={() => onAbout(null)} />
        </div>
      )}
      {recording ? (
        <Recording chat={chat.id} onDone={(voice) => void recorded(voice)} />
      ) : (
        <div className="wa-composer-row">
          <IconButton ref={smile} icon={Smile} type="button" label="Emoji" aria-expanded={emoji} onClick={() => setEmoji(!emoji)} />
          {!editing && <IconButton icon={Paperclip} type="button" label="Send files" onClick={() => void going.choose()} />}
          <textarea
            ref={writing}
            dir="auto"
            className="field wa-box"
            rows={1}
            placeholder={withFiles ? "Add a caption" : "Message"}
            aria-label={withFiles ? "Caption" : "Message"}
            value={shown}
            spellCheck
            onChange={({ target }) => write(target.value)}
            onKeyDown={keys}
            onPaste={paste}
            onBlur={() => setOffer(null)}
          />
          {ready || editing || open ? (
            <button className="icon-button wa-send" type="submit" aria-label={editing ? "Change it" : "Send"} title={editing ? "Change it" : "Send"} disabled={!ready}>
              <SendHorizontal size={18} />
            </button>
          ) : (
            <IconButton icon={Mic} type="button" label="Record a voice message" onClick={() => void record()} />
          )}
        </div>
      )}
      <EmojiPicker open={emoji} anchor={smile} onPick={(one) => insert(one)} onClose={() => setEmoji(false)} />
    </form>
  );
}
