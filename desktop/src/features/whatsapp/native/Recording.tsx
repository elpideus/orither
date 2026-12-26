import { Mic, Pause, SendHorizontal, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { call, useNotice } from "../../../core/link";
import { IconButton, clock } from "../../../ui/kit";
import { onEscape } from "../../../ui/Menu";
import { asked, attempt } from "./act";
import type { Attached } from "./files";

const BARS = 40;
const TYPING_AGAIN = 8_000;

/** A voice message being recorded, by the computer's microphone, in place of the box to write in. */
export function Recording({ chat, onDone }: { chat: string; onDone: (voice: Attached | null) => void }) {
  const [length, setLength] = useState(0);
  const [bars, setBars] = useState<number[]>(() => Array.from({ length: BARS }, () => 0));
  const [paused, setPaused] = useState(false);
  const [ending, setEnding] = useState(false);
  const ended = useRef(false);
  useNotice<{ length: number; loud: number }>("whatsapp", "recording", ({ length, loud }) => {
    setLength(length);
    setBars((bars) => [...bars.slice(1), loud]);
  });
  useEffect(() => {
    const say = () => void call("whatsapp", "typing", { chat, state: "recording" }).catch(() => {});
    say();
    const timer = setInterval(say, TYPING_AGAIN);
    return () => {
      clearInterval(timer);
      void call("whatsapp", "typing", { chat, state: "paused" }).catch(() => {});
      if (!ended.current) void call("whatsapp", "record", { what: "cancel" }).catch(() => {});
    };
  }, [chat]);
  const pause = () => {
    setPaused(!paused);
    void attempt("The recording did not pause", "record", { what: paused ? "resume" : "pause" });
  };
  const send = async () => {
    setEnding(true);
    ended.current = true;
    onDone((await asked<Attached>("Not recorded", "record", { what: "stop" })) ?? null);
  };
  const cancel = () => onDone(null);
  return (
    <div className="wa-recording" role="group" aria-label="Recording a voice message" onKeyDown={onEscape(cancel)}>
      <IconButton icon={Trash2} label="Throw it away" onClick={cancel} />
      <span className="wa-recording-dot" data-paused={paused} />
      <span className="num" role="timer">
        {clock(length / 1_000)}
      </span>
      <span className="wa-recording-bars" aria-hidden>
        {bars.map((loud, index) => (
          <span key={index} style={{ transform: `scaleY(${Math.max(0.08, loud / 100)})` }} />
        ))}
      </span>
      <IconButton icon={paused ? Mic : Pause} label={paused ? "Go on recording" : "Pause"} onClick={pause} />
      <button className="icon-button wa-send" aria-label="Send the voice message" title="Send" disabled={ending || length < 500} autoFocus onClick={() => void send()}>
        <SendHorizontal size={18} />
      </button>
    </div>
  );
}
