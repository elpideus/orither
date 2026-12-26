import { type ReactNode, useState } from "react";

import { call } from "../../core/link";
import { SETUP } from "./cable";
import { CableDrawing, type Plug } from "./Drawing";

/** What the computer calls a phone that does not say its name. */
const NAMELESS = "your phone";
export const your = (name: string) => (name === NAMELESS ? name : `your ${name}`);
export const capital = (words: string) => words.charAt(0).toUpperCase() + words.slice(1);

/**
 * What to do in one line, a word more, and the one button: beside a drawing, or with a large one of the
 * cable. The line stands at the top in every step, and what is below it may be as tall as it likes.
 */
export function Say({ title, about, children, drawing, cable }: { title: string; about?: string; children?: ReactNode; drawing?: ReactNode; cable?: Plug }) {
  const line = <h2 role="status">{title}</h2>;
  if (cable) {
    return (
      <div className="guide" data-drawn="cable">
        {line}
        <CableDrawing plug={cable} />
        <div className="guide-words">{children}</div>
      </div>
    );
  }
  return (
    <div className="guide" data-drawn="phone">
      {drawing}
      <div className="guide-words">
        {line}
        {about && <p className="dim">{about}</p>}
        {children}
      </div>
    </div>
  );
}

export const Waiting = ({ children }: { children: ReactNode }) => (
  <span className="guide-waiting">
    <span className="waiting" />
    {children}
  </span>
);

/** Asks the computer for something, and keeps why it did not work. */
export function useAsking() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const ask = (method: string, body: object = {}) => {
    setBusy(true);
    setProblem(undefined);
    void call(SETUP, method, body)
      .catch((error: unknown) => setProblem(String(error)))
      .finally(() => setBusy(false));
  };
  return { busy, ask, problem: problem && <p className="problem">{problem}</p> };
}
