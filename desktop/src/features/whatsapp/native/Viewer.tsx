import { ChevronLeft, ChevronRight, Download, Forward, Reply, X } from "lucide-react";
import { usePresence } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { IconButton } from "../../../ui/kit";
import { openMenu } from "../../../ui/Menu";
import { Bone, Skeleton } from "../../../ui/Skeleton";
import { fileOf, type Message } from "../client";
import { formatted } from "../format";
import { save } from "./act";
import { UNPLAYABLE, UNSHOWABLE, useFile, usePlayer } from "./files";
import { usePlayable } from "./Moving";
import { Missing, thumbOf } from "./Picture";
import { LANDED, flying, onto, thumbnailOf } from "./flight";
import { useTalk } from "./talk";
import { day, time } from "./time";
import { onlySounding } from "./Voice";

/** As large as the window lets it be, known before it comes. */
function Room({ message, children }: { message: Message; children: ReactNode }) {
  const { width, height } = message.media!;
  const [w, h] = width && height ? [width, height] : [4, 3];
  return (
    <div className="wa-viewer-room" style={{ aspectRatio: `${w} / ${h}`, width: `min(100%, ${Math.max(w, 480)}px, calc((100vh - 176px - var(--watched, 0px)) * ${w / h}))` }}>
      {children}
    </div>
  );
}

/** A soft picture says itself what comes, and a sign on it that something does. Without one there is only its place. */
const Coming = ({ thumb }: { thumb: unknown }) => (thumb ? <span className="waiting" aria-label="Loading" /> : <Skeleton className="over"><Bone width="100%" height="100%" /></Skeleton>);

function Still({ message }: { message: Message }) {
  const { chat } = useTalk();
  const file = useFile(chat, message);
  const [state, setState] = useState<"coming" | "shown" | "broken">("coming");
  const held = file.held?.state;
  useEffect(() => {
    if (!held) file.fetch();
  }, [held]);
  const why = file.held?.state === "failed" ? file.held.why : state === "broken" ? UNSHOWABLE : undefined;
  return (
    <Room message={message}>
      {state !== "shown" && message.media?.thumb && <img className="wa-thumb" src={thumbOf(message.media)} alt="" />}
      {held === "here" && state !== "broken" && (
        <img
          // The conversation has drawn it already, mostly, so that it is sharp as it grows.
          ref={(image) => void (image?.complete && image.naturalWidth > 0 && setState("shown"))}
          className="wa-photo"
          data-shown={state === "shown"}
          decoding="sync"
          src={fileOf(chat, message)}
          alt={message.text || `Photo from ${message.from}`}
          onLoad={() => setState("shown")}
          onError={() => setState("broken")}
        />
      )}
      {why ? <Missing id={message.id} why={why} onAgain={() => (setState("coming"), file.fetch())} /> : state === "coming" && <Coming thumb={message.media?.thumb} />}
    </Room>
  );
}

function Film({ message }: { message: Message }) {
  const { src, problem, failed, load } = usePlayable(message);
  const [ready, setReady] = useState(false);
  const { hold } = usePlayer<HTMLVideoElement>();
  const gif = message.media?.kind === "gif";
  useEffect(() => void load(), []);
  return (
    <Room message={message}>
      {!ready && message.media?.thumb && <img className="wa-thumb" src={thumbOf(message.media)} alt="" />}
      {src && !problem && (
        <video
          ref={hold}
          className="wa-photo"
          data-shown={ready}
          src={src}
          controls={!gif}
          loop={gif}
          muted={gif}
          playsInline
          onLoadedData={({ currentTarget }) => {
            setReady(true);
            if (!gif) onlySounding(currentTarget);
            currentTarget.play().catch(() => {});
          }}
          onError={() => failed(UNPLAYABLE)}
        />
      )}
      {problem ? <Missing id={message.id} why={problem} onAgain={() => void load()} /> : !ready && <Coming thumb={message.media?.thumb} />}
    </Room>
  );
}

/** The chat's pictures and videos, one at a time over the whole window. */
export function Viewer({ messages, id, onMove, onClose, onReply, onForward }: { messages: Message[]; id: string; onMove: (id: string) => void; onClose: () => void; onReply: (message: Message) => void; onForward: (message: Message) => void }) {
  const { chat } = useTalk();
  const box = useRef<HTMLDivElement>(null);
  const at = messages.findIndex((message) => message.id === id);
  const message = messages[at];
  const step = (by: number) => {
    const next = messages[at + by];
    if (next) onMove(next.id);
  };
  const latest = useRef({ step, onClose });
  latest.current = { step, onClose };
  const [present, gone] = usePresence();
  const shown = useRef(id);
  shown.current = id;

  // Opens out of the picture that was clicked, and goes back into it, or into the one reached since.
  useLayoutEffect(() => {
    const room = box.current?.querySelector<HTMLElement>(".wa-viewer-room");
    if (!room) return present ? undefined : gone();
    const thumbnail = thumbnailOf(shown.current);
    if (present) return flying(room, thumbnail, thumbnail ? [onto(room, thumbnail), LANDED] : [{ opacity: 0 }, {}], "--move");
    // From how it is drawn now, should it still be opening.
    const { transform, clipPath, opacity } = getComputedStyle(room);
    room.getAnimations().forEach((animation) => animation.cancel());
    const from = { transform, clipPath: clipPath === "none" ? (LANDED.clipPath as string) : clipPath, opacity };
    flying(room, thumbnail, thumbnail ? [from, onto(room, thumbnail)] : [{ opacity }, { opacity: 0 }], "--pop", gone);
  }, [present, gone]);

  useEffect(() => {
    if (!present) return;
    const before = document.activeElement as HTMLElement | null;
    box.current?.focus({ preventScroll: true });
    const keys = (event: KeyboardEvent) => {
      if (document.querySelector(".shade, .popover")) return;
      if (event.key === "Escape") {
        event.stopPropagation();
        latest.current.onClose();
      }
      // A video's own bar moves through it with the arrows.
      if ((event.target as Element).tagName === "VIDEO") return;
      if (event.key === "ArrowLeft") latest.current.step(-1);
      if (event.key === "ArrowRight") latest.current.step(1);
      if (event.key === "Tab") {
        const stops = [...(box.current?.querySelectorAll<HTMLElement>("button:not(:disabled), a, video") ?? [])];
        const here = stops.indexOf(document.activeElement as HTMLElement);
        event.preventDefault();
        stops.at((here + (event.shiftKey ? -1 : 1)) % stops.length)?.focus();
      }
    };
    window.addEventListener("keydown", keys, true);
    return () => {
      window.removeEventListener("keydown", keys, true);
      before?.focus({ preventScroll: true });
    };
  }, [present]);
  useEffect(() => {
    if (!message) latest.current.onClose();
  }, [message]);
  if (!message) return null;

  return createPortal(
    <div ref={box} className="wa-viewer" data-leaving={present ? undefined : true} role="dialog" aria-modal aria-label="Photos and videos" tabIndex={-1}>
      <div className="wa-viewer-back" />
      <header>
        <span>
          <strong dir="auto">{message.from}</strong>
          <small className="num">
            {day(message.at)}, {time(message.at)}
            {messages.length > 1 && ` · ${at + 1} of ${messages.length}`}
          </small>
        </span>
        <IconButton icon={Reply} label="Reply" onClick={() => onReply(message)} />
        <IconButton icon={Forward} label="Forward" onClick={() => onForward(message)} />
        <IconButton icon={Download} label="Save in Downloads" onClick={() => void save(chat, message.id)} />
        <IconButton icon={X} label="Close" onClick={onClose} />
      </header>
      <div
        className="wa-viewer-stage"
        onClick={({ target, currentTarget }) => target === currentTarget && onClose()}
        onContextMenu={(event) =>
          openMenu(event, message.media?.kind === "image" ? "This photo" : "This video", [
            { icon: Reply, label: "Reply", run: () => onReply(message) },
            { icon: Forward, label: "Forward", run: () => onForward(message) },
            { icon: Download, label: "Save", run: () => void save(chat, message.id) },
            "line",
            { icon: X, label: "Close", keys: "Esc", run: onClose },
          ])
        }
      >
        {message.media?.kind === "image" ? <Still key={`${message.id}/${message.media.better}`} message={message} /> : <Film key={message.id} message={message} />}
      </div>
      {at > 0 && (
        <button className="wa-viewer-step" data-to="before" aria-label="The one before" onClick={() => step(-1)}>
          <ChevronLeft size={26} />
        </button>
      )}
      {at < messages.length - 1 && (
        <button className="wa-viewer-step" data-to="after" aria-label="The next one" onClick={() => step(1)}>
          <ChevronRight size={26} />
        </button>
      )}
      <p dir="auto" className="wa-viewer-words selectable">{formatted(message.text, { mentions: message.mentions, links: true })}</p>
    </div>,
    document.body,
  );
}
