import { useEffect, useMemo, useState } from "react";

import { select, startedAfresh, usePeers, type Afresh, type PeerStatus } from "../core/link";
import { useNav } from "../core/nav";
import { CableGuide } from "../features/setup/Guide";
import { Button, PageHead } from "./kit";
import { Logo } from "./Logo";
import "./Linking.css";

/** Said to whoever had Orither before, until a phone is linked. */
function StartsAfresh({ account }: Afresh) {
  return (
    <div className="link-afresh" role="status">
      <strong>This version of Orither starts afresh.</strong> The phones you had linked and your settings are gone from it, and each phone needs its cable once to be linked again. Your
      files and photos are where they were.
      {account === "listed" && " If WhatsApp on your phone still shows “Orither” under Linked devices, you can log it out there."}
    </div>
  );
}

/**
 * Linking a phone over a cable, or turning on the rest of one that is linked: the whole window follows
 * what the phone does. With no phone yet this is the first thing anyone sees of Orither.
 */
export function Linking({ onDone, rest = false }: { onDone: (phone?: PeerStatus) => void; rest?: boolean }) {
  const phones = usePeers() ?? [];
  const known = useMemo(() => new Set(phones.map(({ id }) => id)), []); // eslint-disable-line react-hooks/exhaustive-deps
  const joined = phones.find(({ id }) => !known.has(id));
  const [afresh, setAfresh] = useState<Afresh | null>(null);
  useEffect(() => void startedAfresh().then(setAfresh), []);

  // The phone just linked is the one to look at.
  const id = joined?.id;
  useEffect(() => void (id && select(id)), [id]);

  // While the setup runs its own buttons are the only way out: "Stop", and the one at its end.
  const [runs, setRuns] = useState(false);
  const first = known.size === 0;
  const leaves = !runs && (!first || joined !== undefined);
  useEffect(() => {
    if (!leaves) return;
    const leave = (event: KeyboardEvent) => event.key === "Escape" && !event.defaultPrevented && !document.querySelector(".popover") && onDone(joined);
    window.addEventListener("keydown", leave);
    return () => window.removeEventListener("keydown", leave);
  });

  return (
    <div className="page linking">
      <PageHead
        title={
          first ? (
            <span className="link-mark">
              <Logo size={22} />
              Orither
            </span>
          ) : rest ? (
            "Set up with a cable"
          ) : (
            "Link a phone"
          )
        }
        back={!first && (leaves && !joined ? true : "off")}
      >
        {leaves && joined && (
          <Button kind="quiet" onClick={() => onDone(joined)}>
            Close
          </Button>
        )}
      </PageHead>
      <div className="page-body link-body">
        <CableGuide first={first} rest={rest} onRun={setRuns} onFinish={(peer) => onDone(phones.find((phone) => phone.id === peer) ?? joined)} />
      </div>
      {!joined && afresh && <StartsAfresh {...afresh} />}
    </div>
  );
}

/** Linking one more phone, or going on with one, as a page of the window. */
export function LinkPage() {
  const { rest, go, back } = useNav();
  return <Linking rest={rest === "cable"} onDone={(phone) => (phone ? go("home", true) : back())} />;
}
