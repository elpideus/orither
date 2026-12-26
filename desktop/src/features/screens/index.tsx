import { useEffect, useState } from "react";

import { Button, Dialog, Option } from "../../ui/kit";
import { answer, askAgain, stop, useFollowScreens, useScreens } from "./state";
import { inTurn, names, type Phone } from "./turn";
import "./screens.css";

/** A click meant for what was here before, or a double click on the question before, answers nothing. */
const READ_FIRST = 600;

function Answers({ phone: { peer } }: { phone: Phone }) {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setReady(true), READ_FIRST);
    return () => clearTimeout(timer);
  }, []);
  return (
    <div className="dialog-actions">
      <Button disabled={!ready} onClick={() => answer(peer, "deny")}>
        Don't allow
      </Button>
      <Button disabled={!ready} onClick={() => answer(peer, "always")} title="It is not asked about again. Settings can change that, on the phone's page.">
        Always allow
      </Button>
      <Button disabled={!ready} onClick={() => answer(peer, "once")}>
        Allow once
      </Button>
    </div>
  );
}

/**
 * Asks before a phone sees this computer's screens, where the system does not, as on Windows. It
 * shows over whatever the window shows, one phone at a time. No answer has the focus and none stands
 * out, since a linked phone can press Enter here. Escape is no, and it goes by itself once nobody
 * answered for two minutes.
 */
export function ScreensQuestion() {
  useFollowScreens();
  const { asking } = useScreens();
  const [shown, setShown] = useState<string>();
  const phone = inTurn(asking, shown);
  useEffect(() => setShown(phone?.peer), [phone?.peer]);
  const more = asking.length - 1;
  return (
    <Dialog key={phone?.peer} open={phone !== undefined} onClose={() => phone && answer(phone.peer, "deny")} title={`Let ${phone?.name} see this computer's screens?`} question>
      <p>It can also use them, as with a mouse and keyboard. Only allow a phone you hold.</p>
      {more > 0 && <p className="screens-more num">{more === 1 ? "1 more phone asks" : `${more} more phones ask`} after this.</p>}
      {phone && <Answers phone={phone} />}
    </Dialog>
  );
}

/** Says at the top of the window, over every page, that phones see this computer's screens. */
export function ScreensWatched() {
  const { watching } = useScreens();
  if (watching.length === 0) return null;
  return (
    <div className="watched" role="status">
      <span className="watched-dot" />
      <strong>
        <span title={names(watching)}>{names(watching)}</span> {watching.length > 1 ? "see" : "sees"} this computer's screens
      </strong>
      <Button onClick={stop}>Stop</Button>
    </div>
  );
}

/** On the page of a phone that was always allowed. */
export function ScreensAllowed({ peer }: { peer: string }) {
  if (!useScreens().allowed.some((phone) => phone.peer === peer)) return null;
  return (
    <Option title="May see this computer's screens without asking" detail="It can also use them, as with a mouse and keyboard.">
      <Button onClick={() => askAgain(peer)}>Ask again</Button>
    </Option>
  );
}
