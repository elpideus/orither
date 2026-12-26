import { Play } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { call } from "../../../core/link";
import { bytes, clock } from "../../../ui/kit";
import type { Media, Message } from "../client";
import { UNPLAYABLE, doneWith, playable, useFile, useNear, usePlayer, whyNot } from "./files";
import { Missing, Thumb, sizeOf } from "./Picture";
import { useTalk } from "./talk";
import { onlySounding } from "./Voice";

/** The address of a file to play, good for as long as what plays it is on the page. */
export function usePlayable(message: Message) {
  const { chat } = useTalk();
  const [src, setSrc] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const kept = useRef<string>(undefined);
  const gone = useRef(false);
  const letGo = () => {
    if (kept.current) doneWith(kept.current);
    kept.current = undefined;
  };
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
      letGo();
    };
  }, []);
  /** It does not play from there. Tried again, it gets a new address. */
  const failed = (why: string | undefined) => {
    setProblem(why);
    if (!why) return;
    letGo();
    setSrc(undefined);
  };
  const load = async () => {
    if (kept.current) return;
    setProblem(undefined);
    try {
      const held = await playable(chat, message);
      // Asked twice at once, the first to come is kept.
      if (gone.current || kept.current) return doneWith(held);
      kept.current = held;
      setSrc(held);
    } catch (error) {
      setProblem(String(error));
    }
  };
  return { src, problem, failed, load };
}

/** GIFs up to this size come by themselves, as pictures do. */
const LIGHT = 8 * 1024 * 1024;

/** A GIF, which WhatsApp sends as a short silent video: it plays over and over while it is on screen. */
export function Gif({ message, media }: { message: Message; media: Media }) {
  const { chat, open } = useTalk();
  const file = useFile(chat, message);
  const { src, problem, failed, load } = usePlayable(message);
  const box = useRef<HTMLDivElement>(null);
  const { player, hold } = usePlayer<HTMLVideoElement>();
  const light = (media.size ?? 0) <= LIGHT;
  useNear(box, light && !src && !problem && file.held?.state !== "failed", () => void load());
  useEffect(() => {
    if (!src || !box.current) return;
    const seen = new IntersectionObserver(([{ isIntersecting }]) => (isIntersecting ? void player.current?.play().catch(() => {}) : player.current?.pause()));
    seen.observe(box.current);
    return () => seen.disconnect();
  }, [src]);
  const missing = problem ?? (file.held?.state === "failed" ? file.held.why : undefined);
  return (
    <div className="wa-picture" ref={box} style={sizeOf(media)} data-missing={Boolean(missing)}>
      <Thumb media={media} />
      {src && <video ref={hold} className="wa-photo" src={src} loop muted playsInline onError={() => failed(UNPLAYABLE)} />}
      <button className="wa-picture-open" aria-label={`Open the GIF from ${message.from}`} onClick={() => open(message.id)} />
      {missing ? <Missing id={message.id} why={missing} onAgain={() => void load()} /> : !src && <span className="wa-play wa-play-gif">GIF</span>}
    </div>
  );
}

/** A round video, as recorded in a chat: it plays where it is. */
export function Round({ message, media }: { message: Message; media: Media }) {
  const { chat } = useTalk();
  const { src, problem, failed, load } = usePlayable(message);
  const { player, hold } = usePlayer<HTMLVideoElement>();
  const [state, setState] = useState<"still" | "opening" | "playing">("still");
  const toggle = async () => {
    if (state === "playing") return player.current?.pause();
    setState("opening");
    await load();
    if (!src) return;
    start();
  };
  const start = () => {
    const element = player.current;
    if (!element) return;
    onlySounding(element);
    element.play().catch((error) => failed(whyNot(error)));
  };
  if (problem) {
    return (
      <div className="wa-round" data-missing="true">
        <Missing id={message.id} why={problem} onAgain={() => void load()} />
      </div>
    );
  }
  return (
    <button className="wa-round" onClick={() => void toggle()} aria-label={state === "playing" ? "Pause the video" : "Play the video"}>
      <Thumb media={media} />
      {src && (
        <video
          ref={hold}
          src={src}
          playsInline
          onLoadedData={start}
          onPlaying={() => {
            setState("playing");
            if (!message.mine && message.state !== "played") void call("whatsapp", "played", { chat, id: message.id }).catch(() => {});
          }}
          onPause={() => setState("still")}
          onError={() => failed(UNPLAYABLE)}
        />
      )}
      {state === "opening" ? <span className="waiting" /> : state !== "playing" && <span className="wa-play"><Play size={26} fill="currentColor" strokeWidth={0} /></span>}
      {state !== "playing" && <span className="wa-length num">{[media.seconds ? clock(media.seconds) : null, media.size ? bytes(media.size) : null].filter(Boolean).join(" · ")}</span>}
    </button>
  );
}
