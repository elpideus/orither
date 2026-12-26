import { useCallback, useEffect, useState } from "react";

import { call, useNotice } from "../../core/link";
import { Button, Dialog } from "../../ui/kit";
import { AI, type Question, type State } from "./types";

/**
 * The question an AI tool's request waits on. It shows over whatever page is open, one at a time,
 * oldest first; Escape is Deny, and a click elsewhere does nothing.
 */
export function AiQuestion() {
  const [asking, setAsking] = useState<Question[]>([]);
  useEffect(() => void call<State>(AI, "state").then((state) => setAsking(state.asking), () => {}), []);
  useNotice<Question>(AI, "asking", (question) => setAsking((shown) => (shown.some(({ id }) => id === question.id) ? shown : [...shown, question])), { everyPhone: true });
  useNotice<{ id: number }>(AI, "settled", ({ id }) => setAsking((shown) => shown.filter((question) => question.id !== id)), { everyPhone: true });

  const current = asking[0];
  const answer = useCallback(
    (reply: "once" | "always" | "deny") => {
      if (!current) return;
      setAsking((shown) => shown.filter(({ id }) => id !== current.id));
      void call(AI, "answer", { id: current.id, answer: reply });
    },
    [current],
  );

  return (
    <Dialog key={current?.id} open={current !== undefined} onClose={() => answer("deny")} title={`An AI tool wants to ${current?.phrase}`} question>
      <p>
        {current?.client}
        {current?.phone && ` · ${current.phone}`}
        {asking.length > 1 && <span className="num"> · {asking.length - 1} more waiting</span>}
      </p>
      <div className="dialog-actions">
        <Button onClick={() => answer("deny")}>Deny</Button>
        <Button onClick={() => answer("always")} title={`“${current?.title}” goes ahead without asking from now on. Settings can change that.`}>
          Always allow
        </Button>
        <Button kind="primary" onClick={() => answer("once")}>
          Allow once
        </Button>
      </div>
    </Dialog>
  );
}
