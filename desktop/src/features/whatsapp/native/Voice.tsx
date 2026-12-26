import { Mic, Pause, Play, RotateCw } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";

import { call } from "../../../core/link";
import { clock } from "../../../ui/kit";
import type { Media, Message } from "../client";
import { doneWith, end, fetchFile, forAnotherApp, playable, useFile, useNear, usePlayer, whyNot } from "./files";
import { OpenOutside } from "./Picture";
import { useTalk } from "./talk";

const BARS = 48;
const SPEEDS = [1, 1.5, 2];
let speed = SPEEDS[0];

/** The one that plays: starting another stops it, as WhatsApp does. */
let sounding: HTMLMediaElement | undefined;

export function onlySounding(element: HTMLMediaElement) {
  if (sounding !== element) sounding?.pause();
  sounding = element;
}

/** Until the player knows how long its sound is, or that it cannot play it, which playing it then says. */
const lengthOf = (element: HTMLMediaElement) =>
  element.readyState > 0 || element.error
    ? undefined
    : new Promise<void>((done) => {
        element.addEventListener("loadedmetadata", () => done(), { once: true });
        element.addEventListener("error", () => done(), { once: true });
      });

/** The voice messages on the page, so that one can start the next. */
const players = new Map<string, () => void>();

/** How loud a voice message is along its length, from 0 to 1, in as many bars as are drawn. */
export function barsOf(waveform: string | null | undefined): number[] {
  const told = waveform ? Uint8Array.from(atob(waveform), (letter) => letter.charCodeAt(0)) : new Uint8Array(0);
  if (told.length === 0) return Array.from({ length: BARS }, () => 0);
  return Array.from({ length: BARS }, (_, bar) => {
    const part = told.subarray(Math.floor((bar * told.length) / BARS), Math.max(Math.floor(((bar + 1) * told.length) / BARS), Math.floor((bar * told.length) / BARS) + 1));
    return Math.min(1, Math.max(...part) / 100);
  });
}

export function Waveform({ bars }: { bars: number[] }) {
  return (
    <svg className="wa-wave" viewBox={`0 0 ${BARS * 4} 24`} preserveAspectRatio="none" aria-hidden>
      {bars.map((loud, bar) => {
        const height = 3 + loud * 19;
        return <rect key={bar} x={bar * 4 + 0.75} y={12 - height / 2} width={2.5} height={height} rx={1.25} />;
      })}
    </svg>
  );
}

/** A voice message or a sound: played here, moved through, and as fast as the person listens. */
export function Voice({ message, media }: { message: Message; media: Media }) {
  const { chat, nextVoice } = useTalk();
  const file = useFile(chat, message);
  const box = useRef<HTMLDivElement>(null);
  const { player: audio, hold } = usePlayer<HTMLAudioElement>();
  const address = useRef<string>(undefined);
  const [state, setState] = useState<"still" | "opening" | "playing">("still");
  const [at, setAt] = useState(0);
  const [length, setLength] = useState(media.seconds ?? 0);
  const [problem, setProblem] = useState<string>();
  const [fast, setFast] = useState(speed);
  const bars = useMemo(() => barsOf(media.waveform), [media.waveform]);

  // Fetched before it is played, so that it plays at once.
  useNear(box, media.kind === "voice" && !file.held, () => void fetchFile(chat, message).catch(() => {}));
  const letGo = () => {
    if (address.current) doneWith(address.current);
    address.current = undefined;
  };
  useEffect(() => letGo, []);

  /** Puts the sound in the player, the first time it is wanted. */
  const ready = async (): Promise<HTMLAudioElement | undefined> => {
    if (!address.current) {
      const held = await playable(chat, message);
      // Asked twice at once, the first to come is kept.
      if (!audio.current || address.current) doneWith(held);
      else {
        address.current = held;
        audio.current.src = held;
      }
    }
    return audio.current ?? undefined;
  };

  const play = async () => {
    setProblem(undefined);
    setState("opening");
    try {
      const element = await ready();
      if (!element) return;
      element.playbackRate = speed;
      setFast(speed);
      if (at > 0 && Math.abs(element.currentTime - at) > 0.3) {
        // Moved before it knows its length, the player of the Linux package stands still there.
        await lengthOf(element);
        element.currentTime = at;
      }
      onlySounding(element);
      await element.play();
      if (!message.mine && message.state !== "played" && media.kind === "voice") void call("whatsapp", "played", { chat, id: message.id }).catch(() => {});
    } catch (error) {
      const why = whyNot(error);
      setState("still");
      setProblem(why);
      // Tried again, it gets a new address.
      if (why) letGo();
    }
  };
  const toggle = () => (state === "playing" ? audio.current?.pause() : void play());

  const latest = useRef(play);
  latest.current = play;
  useEffect(() => {
    players.set(message.id, () => void latest.current());
    return () => void players.delete(message.id);
  }, [message.id]);

  // Smooth along the bars, which the player's own few reports a second are not.
  useEffect(() => {
    if (state !== "playing") return;
    let frame = 0;
    const follow = () => {
      if (audio.current) setAt(audio.current.currentTime);
      frame = requestAnimationFrame(follow);
    };
    follow();
    return () => cancelAnimationFrame(frame);
  }, [state]);

  const why = problem ?? (file.held?.state === "failed" ? file.held.why : undefined);
  const whole = Math.max(length, 0.1);
  return (
    <div className="wa-voice" ref={box} data-heard={message.state === "played"} data-kind={media.kind}>
      <audio
        ref={hold}
        onPlaying={() => setState("playing")}
        onPause={() => setState("still")}
        onEnded={({ currentTarget }) => {
          setAt(0);
          end(currentTarget);
          letGo();
          const next = nextVoice(message.id);
          if (next) players.get(next)?.();
        }}
        onLoadedMetadata={({ currentTarget: { duration } }) => Number.isFinite(duration) && setLength(duration)}
      />
      <button className="wa-voice-play" aria-label={why ? "Try again" : state === "playing" ? "Pause" : "Play"} onClick={toggle} aria-busy={state === "opening"}>
        {state === "opening" ? <span className="waiting" /> : why ? <RotateCw size={17} /> : state === "playing" ? <Pause size={18} fill="currentColor" strokeWidth={0} /> : <Play size={18} fill="currentColor" strokeWidth={0} />}
      </button>
      <div className="wa-voice-bar" style={{ "--done": `${Math.min(100, (at / whole) * 100)}%` } as CSSProperties}>
        <Waveform bars={bars} />
        <Waveform bars={bars} />
        <input
          type="range"
          min={0}
          max={whole}
          step={0.05}
          value={Math.min(at, whole)}
          aria-label={media.kind === "voice" ? "Where in the voice message" : "Where in the sound"}
          aria-valuetext={`${clock(at)} of ${clock(length)}`}
          onChange={({ target }) => {
            const to = Number(target.value);
            setAt(to);
            if (address.current && audio.current) audio.current.currentTime = to;
          }}
        />
      </div>
      <span className="wa-voice-side">
        {state === "playing" || at > 0 ? (
          <button
            className="wa-voice-speed num"
            aria-label={`Speed ${fast}. Change it`}
            onClick={() => {
              speed = SPEEDS[(SPEEDS.indexOf(fast) + 1) % SPEEDS.length];
              setFast(speed);
              if (audio.current) audio.current.playbackRate = speed;
            }}
          >
            {fast}×
          </button>
        ) : (
          media.kind === "voice" && <Mic size={16} aria-label={message.state === "played" ? "Listened to" : "Not listened to yet"} />
        )}
      </span>
      <span className="wa-voice-time num">{clock(state === "playing" || at > 0 ? at : length)}</span>
      {why && (
        <p className="wa-voice-why">
          {why}
          {forAnotherApp(why) && <OpenOutside id={message.id} />}
        </p>
      )}
    </div>
  );
}
