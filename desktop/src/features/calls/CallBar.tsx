import { Copy, Phone, PhoneOff } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";

import { call, media, usePeers } from "../../core/link";
import { timing } from "../../core/motion";
import { Avatar, Button, clock } from "../../ui/kit";
import { menuOf } from "../../ui/Menu";
import { useWritten } from "./contacts";
import { dialled } from "./number";
import { act, describe, useCalls, useCallSound, type PhoneCall } from "./state";
import { SoundSwitch } from "./SoundSwitch";
import "./calls.css";

function useSeconds(since: number, running: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);
  return (now - since) / 1000;
}

function Bar({ entry }: { entry: PhoneCall }) {
  const phones = usePeers() ?? [];
  const phone = phones.find(({ id }) => id === entry.peer);
  const { call: current } = entry;
  const live = current.state === "active" || current.state === "held";
  const seconds = useSeconds(current.since, live);
  const picture = current.picture ? media.url("calls", "picture", { id: current.id }, entry.peer) : undefined;
  const [busy, setBusy] = useState(false);
  const written = useWritten();
  const name = written(current.name || current.number || "Unknown caller");

  const sound = useCallSound(entry.peer);
  const run = (action: "answer" | "decline" | "hangup") => {
    setBusy(true);
    void act(entry, action).catch(() => {}).finally(() => setBusy(false));
  };

  const stays = (live || current.state === "dialing") && sound?.can === false;
  const facts = [
    live && <span className="num">{clock(seconds)}</span>,
    live && current.state === "held" && "On hold",
    live ? current.source === "app" && current.appLabel : describe(entry),
    phone && phones.length > 1 && phone.device.name,
    live && current.source === "app" && current.video && "Video stays on the phone",
    live && sound?.why === "failed" && "The sound stayed on your phone. Choose Computer to try again",
    live && sound?.why === "another" && "The sound is on another computer. Choose Computer to hear it here",
    stays && "Talk on your phone",
    stays && sound.detail,
  ].filter(Boolean);

  const { number } = current;
  const entries = () => [
    current.state === "ringing" && current.can.answer && { icon: Phone, label: "Answer", disabled: busy, run: () => run("answer") },
    current.state === "ringing" && current.can.decline && { icon: PhoneOff, label: "Decline", disabled: busy, run: () => run("decline") },
    current.state !== "ringing" && current.can.hangup && { icon: PhoneOff, label: "Hang up", disabled: busy, danger: true, run: () => run("hangup") },
    "line" as const,
    number !== null && { icon: Copy, label: "Copy number", run: () => void call("clipboard", "copy", { text: dialled(written(number)) }) },
  ];

  return (
    <motion.article {...menuOf(name, entries)} className="call-bar" data-state={current.state} aria-label={`${describe(entry)}, ${name}`} initial={{ opacity: 0, y: 24 }} animate={{ opacity: 1, y: 0, transition: timing.pop }} exit={{ opacity: 0, y: 12, transition: timing.popOut }}>
      <Avatar name={name} src={picture} size={40} />
      <div className="call-words">
        <strong>{name}</strong>
        <p>
          {facts.map((fact, index) => (
            <span key={index}>{fact}</span>
          ))}
        </p>
      </div>
      {live && sound?.can && <SoundSwitch sound={sound} />}
      {current.state === "ringing" && current.can.decline && (
        <Button onClick={() => run("decline")} disabled={busy}>
          Decline
        </Button>
      )}
      {current.state === "ringing" && current.can.answer && (
        <Button kind="primary" onClick={() => run("answer")} disabled={busy}>
          <Phone size={15} />
          {sound?.can === false ? "Answer on your phone" : "Answer"}
        </Button>
      )}
      {current.state !== "ringing" && current.can.hangup && (
        <Button kind="danger" onClick={() => run("hangup")} disabled={busy}>
          <PhoneOff size={15} />
          Hang up
        </Button>
      )}
    </motion.article>
  );
}

/**
 * Calls on every phone, along the bottom of the window whatever page is open. It takes room of its
 * own rather than covering the page, where WhatsApp Web's view would be drawn over it.
 */
export function CallBar() {
  const calls = useCalls();
  return (
    <div className="call-bars" role="region" aria-label="Calls" aria-live="assertive">
      <AnimatePresence initial={false}>
        {calls.map((entry) => (
          <Bar key={`${entry.peer}/${entry.call.id}`} entry={entry} />
        ))}
      </AnimatePresence>
    </div>
  );
}
