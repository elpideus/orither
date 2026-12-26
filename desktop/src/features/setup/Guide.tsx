import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import { Button, Group, Option, Select, useSlow } from "../../ui/kit";
import { setupIsShown, useCables, type At, type Phone } from "./cable";
import { PhoneDrawing } from "./Drawing";
import { capital, Say, useAsking, Waiting, your } from "./parts";
import { Progress } from "./Rows";
import { Ready, Run, StopSetup } from "./Run";
import { follow, label, shown, type Kept } from "./several";
import { BeforeDebugging, Steps } from "./Steps";
import "./setup.css";

/** A cable without data wires shows the computer nothing at all, so only time tells. */
const PATIENCE = 20_000;

function NoPhone({ first, rest }: Pick<GuideProps, "first" | "rest">) {
  const long = useSlow(true, PATIENCE);
  return (
    <Say title="Plug your phone in" cable="out">
      <p>{first ? "Its apps, messages, calls and photos come to this computer." : rest ? "That turns on everything else." : "It joins the phones you have here."} The next steps show here.</p>
      <p className="dim">You need the cable only this once.</p>
      <p className="guide-hint" data-shown={long || undefined}>
        Nothing yet? Some cables only charge. Try another cable, or another port on this computer.
      </p>
    </Say>
  );
}

function Allow({ phone: { id, name, brand, step, long } }: { phone: At<"allow"> }) {
  const { busy, ask, problem } = useAsking();
  return (
    <Say title={step.title} about={capital(name)} drawing={<PhoneDrawing screen={step.screen} brand={brand} />}>
      {step.detail && <p>{step.detail}</p>}
      {long && (
        <>
          <p>No question there? Unlock the phone. If it still does not show, let the phone ask again.</p>
          <div className="guide-actions">
            <Button onClick={() => ask("ask-again", { id })} disabled={busy}>
              Ask again
            </Button>
          </div>
        </>
      )}
      {problem}
    </Say>
  );
}

function Unready({ phone: { id, name, detail } }: { phone: At<"unready"> }) {
  const { busy, ask, problem } = useAsking();
  return (
    <Say title={capital(`${your(name)} does not answer yet`)} cable="in">
      <p>{detail}</p>
      <div className="guide-actions">
        <Button onClick={() => ask("ask-again", { id })} disabled={busy}>
          Try again
        </Button>
      </div>
      {problem}
    </Say>
  );
}

function Driver({ phone: { id, name, detail, searching, page } }: { phone: At<"driver"> }) {
  const { busy, ask, problem } = useAsking();
  return (
    <Say title={`Windows cannot talk to ${your(name)} yet`} cable="in">
      <p>{detail}</p>
      <div className="guide-actions">
        {searching ? (
          <Waiting>Windows is looking for the driver</Waiting>
        ) : (
          <Button kind="primary" onClick={() => ask("driver", { id })} disabled={busy}>
            Look for the driver
          </Button>
        )}
        {page && (
          <Button kind="quiet" onClick={() => void invoke("plugin:opener|open_url", { url: page })}>
            Get it from the phone's maker
          </Button>
        )}
      </div>
      {problem}
    </Say>
  );
}

function Held({ phone: { name, holders } }: { phone: At<"held"> }) {
  const { busy, ask, problem } = useAsking();
  if (holders.length === 0) {
    return (
      <Say title={`Another program is using ${your(name)}`} cable="in">
        <p>Quit Android Studio, scrcpy or whatever else uses phones over the cable. If nothing does, start the connection again.</p>
        <div className="guide-actions">
          <Button kind="primary" onClick={() => ask("restart-adb")} disabled={busy}>
            Start the connection again
          </Button>
        </div>
        {problem}
      </Say>
    );
  }
  return (
    <Say title={`Another program is using ${your(name)}`} cable="in">
      <p>Only one program at a time can use a phone over the cable. Stop the other one, and Orither goes on by itself.</p>
      <Group>
        {holders.map((holder) => (
          <Option
            key={holder.pid}
            title={holder.name}
            detail={
              <>
                Running {holder.since}
                <br />
                {holder.folder}
              </>
            }
          >
            {holder.stoppable ? (
              <Button kind={holders.length === 1 ? "primary" : undefined} onClick={() => ask("stop-program", { pid: holder.pid })} disabled={busy}>
                Stop
              </Button>
            ) : (
              "Another user's"
            )}
          </Option>
        ))}
      </Group>
      {problem}
    </Say>
  );
}

function Stopped({ phone: { id, name, brand, rows, stop } }: { phone: At<"stopped"> }) {
  const { busy, ask, problem } = useAsking();
  return (
    <div className="guide-stopped">
      <header>
        <h2 role="status">{stop.title}</h2>
        <p className="dim">{capital(name)}</p>
        <p>{stop.detail}</p>
      </header>
      {stop.steps.length > 0 ? <Steps steps={stop.steps} brand={brand} /> : <Progress rows={rows.filter(({ state }) => state === "failed" || state === "on")} />}
      {stop.again && (
        <Button kind="primary" size="large" onClick={() => ask("again", { id })} disabled={busy}>
          {stop.again}
        </Button>
      )}
      {problem}
    </div>
  );
}

function PhoneView({ phone, first, onFinish }: { phone: Phone } & Omit<GuideProps, "onRun">) {
  switch (phone.at) {
    case "steps":
      return <BeforeDebugging phone={phone} />;
    case "connecting":
      return (
        <Say title={`Found ${your(phone.name)}`} cable="now">
          <Waiting>Connecting</Waiting>
        </Say>
      );
    case "allow":
      return <Allow phone={phone} />;
    case "unready":
      return <Unready phone={phone} />;
    case "driver":
      return <Driver phone={phone} />;
    case "held":
      return <Held phone={phone} />;
    case "ready":
      return <Ready phone={phone} />;
    case "working":
    case "done":
      return <Run phone={phone} first={first} onFinish={onFinish} />;
    case "paused":
      return (
        <Say title={`Plug ${your(phone.name)} back in`} cable="out">
          <p>The setup goes on by itself from where it was.</p>
          <StopSetup id={phone.id} />
        </Say>
      );
    case "stopped":
      return <Stopped phone={phone} />;
  }
}

interface GuideProps {
  /** Nobody has used Orither here yet. */
  first: boolean;
  /** The phone is linked, and only lacks something. */
  rest: boolean;
  /** The person is through, with the phone that was set up if the computer knows it. */
  onFinish: (peer: string | null) => void;
  /** Whether a setup is at work, waits for its cable, or is over and waits for its last button. */
  onRun: (runs: boolean) => void;
}

/** Setting up a phone over a cable: the computer watches what the phone does, and this says only the next thing. */
export function CableGuide({ onRun, ...props }: GuideProps) {
  const cables = useCables();
  const [kept, setKept] = useState<Kept>({ came: [] });
  const phones = cables?.phones ?? [];
  const now = follow(kept, phones);
  if (now !== kept) setKept(now);
  const plugged = shown(phones, now.picked);
  // The computer forgets a phone that is unplugged, which a finished one is told it may be.
  const finished = useRef<Phone>(undefined);
  if (plugged) finished.current = plugged.at === "done" ? plugged : undefined;
  const phone = plugged ?? finished.current;
  const runs = phone?.at === "working" || phone?.at === "paused" || phone?.at === "done";
  useEffect(() => onRun(runs), [onRun, runs]);
  useEffect(() => {
    setupIsShown.set(runs);
    return () => setupIsShown.set(false);
  }, [runs]);
  if (!cables) return null;
  return (
    <div className="cable-guide">
      {plugged && phones.length > 1 && (
        <p className="guide-pick">
          <Select label="Phone on the cable" value={plugged.id} options={phones.map(({ id }) => ({ value: id, label: label(phones, now.came, id) }))} onChange={(picked) => setKept({ ...now, picked })} />
        </p>
      )}
      {cables.problem ? (
        <Say title={cables.problem.title} cable="out">
          <p>{cables.problem.detail}</p>
        </Say>
      ) : phone ? (
        <PhoneView key={`${phone.id}-${phone.at === "done" ? "working" : phone.at}`} phone={phone} {...props} />
      ) : (
        <NoPhone {...props} />
      )}
    </div>
  );
}
