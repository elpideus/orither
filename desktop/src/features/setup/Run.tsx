import { useState } from "react";

import { askFor } from "../../core/access";
import { useHere, usePeers } from "../../core/link";
import { Button, Group, Option } from "../../ui/kit";
import { DevicePicture } from "../devices/DevicePicture";
import { readyHere, type Device } from "../settings/devices";
import { NotReady } from "../settings/MakeReady";
import type { At, Row, Waits } from "./cable";
import { CableDrawing, PhoneDrawing } from "./Drawing";
import { capital, useAsking, your } from "./parts";
import { Plan, Progress } from "./Rows";

/** Rows about the setup itself, which are no news once it is over. */
const OWN = ["app", "link"];
const works = ({ id, state }: Row) => !OWN.includes(id) && (state === "on" || state === "partly" || state === "failed");
/** The phone's sound and camera also take something on this computer, which the phone knows nothing of. */
const SOUND = "sound";
const isOn = ({ state }: Row) => state === "on" || state === "partly";

/** Everything the setup will do, before it does any of it. */
export function Ready({ phone: { id, name, rows } }: { phone: At<"ready"> }) {
  const [skip, setSkip] = useState<string[]>([]);
  const { busy, ask, problem } = useAsking();
  return (
    <div className="guide" data-drawn="run">
      <CableDrawing plug="in" />
      <div className="guide-words">
        <h2 role="status">{`Set up ${your(name)}`}</h2>
        <p>
          This is what Orither turns on, and nothing else.
          {rows.some(({ optional, state }) => optional && state === "will") && " What you leave out you can turn on later, on the phone."}
        </p>
        <Plan rows={rows} skip={skip} onSkip={setSkip} />
        <div className="guide-actions">
          <Button kind="primary" size="large" onClick={() => ask("start", { id, skip })} disabled={busy}>
            Set up my phone
          </Button>
        </div>
        {problem}
      </div>
    </div>
  );
}

/** Leaves the setup where it is. What is on stays on, and the list that comes back says so. A question that can be left out says so instead. */
export function StopSetup({ id, waits = null }: { id: string; waits?: Waits | null }) {
  const { busy, ask, problem } = useAsking();
  return (
    <>
      <div className="guide-actions">
        {waits?.again && (
          <Button kind="primary" size="large" onClick={() => ask("again", { id })} disabled={busy}>
            {waits.again}
          </Button>
        )}
        <Button kind="quiet" onClick={() => ask(waits?.skip ? "skip" : "cancel", { id })} disabled={busy}>
          {waits?.skip ?? "Stop"}
        </Button>
      </div>
      {problem}
    </>
  );
}

function Left({ phone: { id, peer, left, quicker } }: { phone: At<"done"> }) {
  const { busy, ask, problem } = useAsking();
  if (left.length === 0) return null;
  return (
    <>
      <Group title="The phone asks you for the rest">
        {left.map((one) => (
          <Option key={one.title} title={one.title} detail={one.detail}>
            {peer && <Button onClick={() => void askFor(one.id, peer).catch(() => {})}>Open on the phone</Button>}
          </Option>
        ))}
        <Option title="Did it on the phone?">
          <Button kind="quiet" onClick={() => ask("forget", { id })} disabled={busy}>
            Look again
          </Button>
        </Option>
        {quicker && <Option title="Quicker, if your phone lets you" detail={quicker} />}
      </Group>
      {problem}
    </>
  );
}

/** The setup at work, and its end, in one frame: each row ticks where it stands, and the computer in the drawing fills up. */
export function Run({ phone, first, onFinish }: { phone: At<"working"> | At<"done">; first: boolean; onFinish: (peer: string | null) => void }) {
  const { id, name, brand, rows } = phone;
  const done = phone.at === "done";
  const waits = phone.at === "working" ? phone.waits : null;
  const offline = phone.at === "done" ? phone.offline : null;
  const wanted = rows.filter(({ state }) => state !== "skipped" && state !== "turned-off");
  const devices = useHere<Device[]>("hardware", "devices");
  const linked = usePeers()?.find(({ id: one }) => phone.at === "done" && one === phone.peer);
  const came = rows.filter(works).map((row) => (row.id === SOUND && devices.data ? { ...row, title: readyHere(devices.data) } : row));
  return (
    <div className="guide" data-drawn="run">
      {waits && !waits.again ? <PhoneDrawing screen={waits.step.screen} brand={brand} /> : <CableDrawing plug={done && !offline ? "gone" : "in"} filled={done ? 1 : wanted.filter(isOn).length / wanted.length} />}
      <div className="guide-words">
        <h2 role="status">
          {linked && <DevicePicture phone={linked} size={48} snug />}
          {waits ? waits.step.title : capital(done ? `${your(name)} is ready` : `setting up ${your(name)}`)}
        </h2>
        {waits ? (
          <>
            {waits.step.detail && <p>{waits.step.detail}</p>}
            {waits.seconds && <p>The phone waits {waits.seconds} seconds for you.</p>}
          </>
        ) : (
          <p>{offline ? `${offline} This works now:` : done ? "This works now, without the cable:" : "Leave the cable in until this is done."}</p>
        )}
        <Progress rows={done ? came : rows} />
        {done ? (
          <>
            {came.some(({ id }) => id === SOUND) && <NotReady devices={devices} />}
            <Left phone={phone} />
            <div className="guide-actions">
              <Button kind="primary" size="large" onClick={() => onFinish(phone.peer)}>
                {first ? "Start using Orither" : "Done"}
              </Button>
            </div>
          </>
        ) : (
          <StopSetup id={id} waits={waits} />
        )}
      </div>
    </div>
  );
}
