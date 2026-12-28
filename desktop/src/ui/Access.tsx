import { Check, Minus } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useState } from "react";

import { ACCESS, askFor, isTurnedOff, limits, needs, useAccess, type Access } from "../core/access";
import { usePhone, type PeerStatus } from "../core/link";
import { useNav } from "../core/nav";
import { askedAs, bySwitch, comesByItself, inTurn, waitsAtPhone, wantsCable, type Switch } from "../core/switches";
import { Button, Empty, Group, Notice, Option } from "./kit";
import { Bone, Skeleton, times, uneven, Words } from "./Skeleton";
import "./Access.css";

/** Where the phone shows a step once it was asked for one. */
const SHOWN = { screen: "Continue on the phone", notification: "Tap the notification on the phone" };

/** Leads into the setup over the cable, which turns on whatever the phone lacks. */
function PlugIn({ kind }: { kind?: "primary" }) {
  const { go } = useNav();
  return (
    <Button kind={kind} onClick={() => go("link/cable")}>
      Set up with a cable
    </Button>
  );
}

/** Turns something on: the phone shows the step, or a cable does it once. What the person turned off is only asked for. */
export function TurnOn({ access, peer, kind, label = waitsAtPhone(access) ? "Open on the phone" : "Turn on" }: { access: Access; peer: string; kind?: "primary" | "quiet"; label?: string }) {
  const [asked, setAsked] = useState<string>();
  const ask = () => {
    setAsked("Asking the phone…");
    askFor(askedAs(access), peer).then(
      ({ shown }) => setAsked(SHOWN[shown]),
      (error: unknown) => setAsked(String(error)),
    );
  };
  if (wantsCable(access)) return <PlugIn kind={kind === "primary" ? kind : undefined} />;
  if (comesByItself(access)) return null;
  const theirs = isTurnedOff(access);
  return (
    <>
      {asked && <span role="status">{asked}</span>}
      <Button kind={theirs ? "quiet" : kind} onClick={ask} aria-label={`${theirs ? "Ask on the phone" : label}: ${ACCESS[access.id].title}`}>
        {asked ? "Show again" : theirs ? "Ask on the phone" : label}
      </Button>
    </>
  );
}

/** What is lost, and what it takes. */
const why = (access: Access) => (isTurnedOff(access) ? `${ACCESS[access.id].title}: turned off on the phone.` : `${ACCESS[access.id].off} ${needs(access)}`.trim());

/** Something the phone in focus says is off, or undefined while it is on, about to be, or the phone cannot say. */
export function useOff(id: string): Access | undefined {
  const access = useAccess();
  return access.data?.items.find((item) => item.id === id && item.state === "off" && !item.missing.includes("starting"));
}

/** One line on a page whose phone does not allow all of it. */
export function OffNotice({ access }: { access: Access }) {
  const phone = usePhone();
  if (!phone) return null;
  return (
    <Notice
      action={
        phone.online && (
          <span className="settings-state">
            <TurnOn access={access} peer={phone.id} />
          </span>
        )
      }
    >
      {why(access)}
    </Notice>
  );
}

/** A whole page the phone does not allow yet. */
export function OffPage({ access }: { access: Access }) {
  const phone = usePhone();
  if (!phone) return null;
  return (
    <Empty title={isTurnedOff(access) ? "Turned off on the phone" : ACCESS[access.id].off.replace(/\.$/, "")}>
      <p>{isTurnedOff(access) ? `${ACCESS[access.id].title} can be turned on again in Orither on ${phone.device.name}.` : needs(access)}</p>
      {phone.online && (
        <span className="settings-state">
          <TurnOn access={access} peer={phone.id} kind="primary" />
        </span>
      )}
    </Empty>
  );
}

/**
 * Goes through what is off, or through `only` some of it, one step after another on the phone. A step
 * is over once the phone says that its switch is on, or when it is skipped.
 */
function useWalk(all: Access[], peer: string) {
  const [skipped, setSkipped] = useState<string[]>();
  const [only, setOnly] = useState<string[]>();
  const [said, setSaid] = useState<string>();
  const left = inTurn(only ? all.filter(({ id }) => only.includes(id)) : all).filter(([first]) => !skipped?.includes(first.id));
  const now = skipped ? left[0] : undefined;
  const id = now && askedAs(now[0]);
  // One thing can need several steps, and is asked for again when the next one is up.
  const missing = now?.[0].missing.join();

  const show = useCallback(() => {
    if (!id) return () => {};
    let live = true;
    setSaid("Asking the phone…");
    askFor(id, peer).then(
      ({ shown }) => live && setSaid(`${SHOWN[shown]}.`),
      (error: unknown) => live && setSaid(String(error)),
    );
    return () => void (live = false);
  }, [id, peer]);
  useEffect(() => show(), [show, missing]);
  // The last step is behind, so what was skipped can be offered again.
  const over = skipped !== undefined && now === undefined;
  useEffect(() => {
    if (over) setSkipped(undefined);
  }, [over]);

  return {
    now,
    said,
    more: left.length - 1,
    start: (some?: Access[]) => {
      setOnly(some?.map(({ id }) => id));
      setSkipped([]);
    },
    stop: () => setSkipped(undefined),
    show: () => void show(),
    skip: () => setSkipped([...(skipped ?? []), ...(now ?? []).map(({ id }) => id)]),
  };
}

/** The one button for all of it, and while it is at work, how far it is. The row of the step the phone shows stands out. */
function WalkRow({ walk: { now, said, more, start, stop, show, skip } }: { walk: ReturnType<typeof useWalk> }) {
  if (!now) {
    return (
      <Option title="All of these, one after another" detail="The phone shows each switch in turn. You can skip any of them.">
        <Button kind="primary" onClick={() => start()}>
          Turn these on
        </Button>
      </Option>
    );
  }
  return (
    <Option
      title="Turning these on"
      detail={
        <span role="status">
          {said} {more > 0 && `${more} more after this.`}
        </span>
      }
    >
      <Button kind="quiet" onClick={stop}>
        Stop
      </Button>
      <Button kind="quiet" onClick={show}>
        Show again
      </Button>
      <Button onClick={skip}>Skip</Button>
    </Option>
  );
}

/** What one switch covers, with a button for it alone. */
function SwitchRow({ covers: { by, items }, now = [], children }: { covers: Switch; now?: Access[]; children?: ReactNode }) {
  const [first] = items;
  const detail = items.length === 1 ? why(first) : by === "questions" ? "The phone asks for each." : needs(first);
  return (
    <Option
      data-now={items.some((item) => now.includes(item))}
      title={items.map((item) => (
        <span key={item.id} className="access-line" data-now={now.includes(item)}>
          {ACCESS[item.id].title}
        </span>
      ))}
      detail={detail}
    >
      {children}
    </Option>
  );
}

const ORDER = Object.keys(ACCESS);

/** All of it before the phone said what it allows. Most often it allows all of it. */
export const AccessBones = () => (
  <Skeleton className="settings-group">
    <h3>
      <Words wide="5rem" />
    </h3>
    <div className="settings-options">
      <div className="access-works">
        {times(ORDER.length, (at) => (
          <div key={at} className="access-work">
            <Bone width={15} style={{ borderRadius: 4 }} />
            <Words wide={`${uneven(at, 6, 13)}rem`} />
          </div>
        ))}
      </div>
    </div>
  </Skeleton>
);

/**
 * What a phone does for this computer: what can be turned on, with one button for all of it, and what works.
 * What this computer is not ready for (`notHere`) does not, though the phone allows it.
 */
export function AccessList({ phone, notHere }: { phone: PeerStatus; notHere: string[] }) {
  const access = useAccess(phone.id);
  const items = ORDER.flatMap((id) => access.data?.items.find((item) => item.id === id) ?? []);
  const wired = items.filter((item) => item.state === "off" && wantsCable(item));
  const waits = items.filter((item) => item.state === "off" && comesByItself(item));
  const off = items.filter((item) => item.state === "off" && !isTurnedOff(item) && !wantsCable(item) && !comesByItself(item));
  const walk = useWalk(off, phone.id);
  if (items.length === 0) return access.loading && !access.data && !access.away ? <AccessBones /> : null;
  const theirs = items.filter((item) => item.state === "off" && isTurnedOff(item));
  const unsure = items.filter(({ state, unsure }) => unsure && state !== "off" && state !== "never");
  const works = items.filter(({ id, state, unsure }) => (state === "ready" || state === "asks") && !unsure && !notHere.includes(id));
  const never = items.filter(({ state }) => state === "never");
  return (
    <div data-away={access.away}>
      {wired.length > 0 && (
        <Group>
          <Option title="Plug it in once to turn on the rest" detail={`${wired.map(({ id }) => ACCESS[id].title).join(", ")}.`}>
            <PlugIn />
          </Option>
        </Group>
      )}
      {off.length + unsure.length > 0 && (
        <Group title="Can be turned on">
          {!access.away && (walk.now || inTurn(off).length > 1) && <WalkRow walk={walk} />}
          {bySwitch(off).map((covers) => (
            <SwitchRow key={covers.id} covers={covers} now={walk.now}>
              {!access.away &&
                !walk.now &&
                (covers.by === "questions" && covers.items.length > 1 ? (
                  <Button kind="quiet" onClick={() => walk.start(covers.items)} aria-label={`Turn on: ${covers.items.map(({ id }) => ACCESS[id].title).join(", ")}`}>
                    Turn on
                  </Button>
                ) : (
                  <TurnOn key={covers.items[0].id} access={covers.items[0]} peer={phone.id} kind="quiet" />
                ))}
            </SwitchRow>
          ))}
          {unsure.map((item) => (
            <Option key={item.id} title={ACCESS[item.id].title} detail="This phone doesn't tell Orither whether it is on.">
              {!access.away && <TurnOn access={item} peer={phone.id} kind="quiet" label="Check on the phone" />}
            </Option>
          ))}
        </Group>
      )}
      {waits.length > 0 && (
        <Group title="Comes back by itself">
          {bySwitch(waits).map((covers) => (
            <SwitchRow key={covers.id} covers={covers} />
          ))}
        </Group>
      )}
      {works.length > 0 && (
        <Group title={access.away ? "Works while it is connected" : "Works now"}>
          <ul className="access-works">
            {works.map((item) => (
              <li key={item.id}>
                {!access.away && <Check size={15} />}
                <span>
                  {ACCESS[item.id].title}
                  {limits(item) && <small>{limits(item)}</small>}
                </span>
              </li>
            ))}
          </ul>
        </Group>
      )}
      {theirs.length > 0 && (
        <Group title="Turned off on the phone">
          {theirs.map((item) => (
            <Option key={item.id} title={ACCESS[item.id].title}>
              {!access.away && <TurnOn access={item} peer={phone.id} />}
            </Option>
          ))}
        </Group>
      )}
      {never.length > 0 && (
        <Group title="Not on this phone">
          <ul className="access-works">
            {never.map(({ id }) => (
              <li key={id}>
                <Minus size={15} />
                {ACCESS[id].title}
              </li>
            ))}
          </ul>
        </Group>
      )}
    </div>
  );
}
