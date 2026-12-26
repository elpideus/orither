import { type KeyboardEvent, useEffect, useId, useLayoutEffect } from "react";

import { call, type PeerStatus } from "../../core/link";
import { store, useStore } from "../../core/store";
import { foot } from "../../ui/foot";
import { Button } from "../../ui/kit";
import { useWriting } from "../../ui/useWriting";
import { useWritten } from "../calls/contacts";
import { textSent, useThreadName, type Thread } from "../chats";
import { findCode } from "./code";
import { type Answer as Typed, canSend, lookedAt, NOTHING, type Outcome, settled, whyNot, written } from "./answers";

const TALLEST = 168;
/** The phone's SMS app stores a text a moment after it takes it. */
const STORED_WITHIN = 2_000;

/** By phone and conversation, so that what was typed, or is on its way, is still there when one comes back to it. */
const answers = store<Record<string, Typed>>({});
const put = (key: string, answer: Typed) => answers.set({ ...answers.get(), [key]: answer });

interface AnswerProps {
  phone: PeerStatus;
  thread: Thread;
  /** The person's own texts in this conversation, once they loaded. */
  mine: string[] | undefined;
  /** Another one each time the person opens the conversation to write in it. */
  write?: object;
}

/** Answers the conversation, where the phone can, and says to whom. */
export function Answer({ phone, thread, mine, write }: AnswerProps) {
  const id = useId();
  const key = `${phone.id}/${thread.id}`;
  const answer = useStore(answers)[key] ?? NOTHING;
  const { text, sending, problem } = answer;
  const [box, writing] = useWriting();
  const asWritten = useWritten();
  const threadName = useThreadName();

  useLayoutEffect(() => {
    const field = box.current;
    if (!field) return;
    field.style.height = "auto";
    field.style.height = `${Math.min(field.scrollHeight + 2, TALLEST)}px`;
  }, [text]);
  useEffect(() => {
    const now = answers.get()[key];
    const next = now && lookedAt(now, mine);
    if (next && next !== now) put(key, next);
  }, [key, mine]);
  useEffect(() => {
    if (write) box.current?.focus();
  }, [write]);

  const can = phone.online && thread.reply === true;
  // A phone that says nothing of answering has no way to.
  if (!can && !text) return phone.online && thread.reply === false ? <p ref={foot} className="answer-not">{whyNot(thread.why, findCode(thread.snippet) !== null)}</p> : null;

  const send = async () => {
    // Read anew: a second press comes before React has drawn the first.
    if (!can || !canSend(answers.get()[key] ?? NOTHING)) return;
    put(key, { text, sending: true });
    const outcome = await call<Outcome>("sms", "reply", { peer: phone.id, thread: thread.id, address: thread.address, text }).catch((error: unknown): Outcome => ({ is: "refused", why: String(error) }));
    put(key, settled(text, mine, outcome));
    textSent();
    if (outcome.is === "sent") setTimeout(textSent, STORED_WITHIN);
  };
  const keys = (event: KeyboardEvent) => {
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    void send();
  };
  const said = problem ?? (!phone.online ? `${phone.device.name} is not connected.` : !can ? whyNot(thread.why, findCode(thread.snippet) !== null) : undefined);
  return (
    <form
      ref={foot}
      className="answer"
      onSubmit={(event) => {
        event.preventDefault();
        void send();
      }}
    >
      <p id={id} className="answer-to">
        To <strong dir="auto">{threadName(thread)}</strong>
        {thread.name && <span className="num selectable">{asWritten(thread.address)}</span>}
      </p>
      <div className="answer-row">
        <textarea
          ref={writing}
          dir="auto"
          className="field"
          rows={1}
          placeholder="Text message"
          aria-label="Text message"
          aria-describedby={id}
          value={text}
          readOnly={sending}
          spellCheck
          onChange={({ target }) => put(key, written(answer, target.value))}
          onKeyDown={keys}
        />
        <Button kind="primary" type="submit" disabled={!can || !canSend(answer)}>
          {sending ? "Sending…" : "Send"}
        </Button>
      </div>
      {said && !sending && (
        <p className={problem ? "problem" : "dim"} role="status">
          {said}
        </p>
      )}
    </form>
  );
}
