import { useEffect, useState } from "react";

import { call, diagnose, useHere, useNotice, type PeerStatus } from "../../core/link";
import { Button, Notice } from "../../ui/kit";

/** What the computer's own firewall does to phones. Only Windows says so. */
interface Firewall {
  supported: boolean;
  blocked: boolean;
  /** Whether Orither can let phones in, with an administrator's permission. */
  fixable: boolean;
}

/** Says when the computer's firewall keeps phones out, and lets them in with one button. */
export function FirewallNotice() {
  const { data, reload } = useHere<Firewall>("firewall", "state");
  const [state, setState] = useState<"asking" | "done">();
  const [problem, setProblem] = useState<string>();
  useNotice("firewall", "changed", reload, { everyPhone: true });

  const allow = () => {
    setState("asking");
    setProblem(undefined);
    call<Firewall>("firewall", "allow").then(
      ({ blocked }) => {
        setState(blocked ? undefined : "done");
        reload();
      },
      (error: unknown) => {
        setState(undefined);
        setProblem(String(error));
      },
    );
  };

  if (!data?.supported) return null;
  if (!data.blocked) return state === "done" ? <Notice>Done. Your phone can now reach Orither on your network.</Notice> : null;
  if (!data.fixable) {
    return (
      <Notice>
        <strong>Windows is blocking all incoming connections.</strong> Turn off “Block all incoming connections” in Windows Security, under Firewall and network protection.
      </Notice>
    );
  }
  return (
    <Notice
      action={
        <Button onClick={allow} disabled={state === "asking"}>
          Let my phone in
        </Button>
      }
    >
      <strong>Windows is blocking your phone.</strong> It may connect slowly, or not at all without internet. Windows asks for an administrator's permission once.
      {problem && <p className="problem">{problem}</p>}
    </Notice>
  );
}

/** The same for Home, only once the firewall is what sends `phone` the longer way. */
export function KeptApart({ phone }: { phone: PeerStatus }) {
  const blocked = useHere<Firewall>("firewall", "state").data?.blocked;
  const [apart, setApart] = useState(false);
  const relayed = phone.route === "relay";
  useEffect(() => {
    // Once shown it stays, so that it can say that it worked.
    if (blocked && relayed) void diagnose(phone.id).then(({ reason }) => reason === "kept_apart" && setApart(true), () => {});
  }, [blocked, relayed, phone.id]);
  return apart && <FirewallNotice />;
}
