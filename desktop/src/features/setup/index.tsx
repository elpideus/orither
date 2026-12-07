import { CircleCheck, MousePointerClick, Smartphone, TriangleAlert, Usb } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { Feature } from "../../core/feature";
import { announce, dismiss } from "../../core/island";
import { call, useNotice } from "../../core/link";
import { Button } from "../../ui/kit";
import "./setup.css";

const ID = "setup";
const POLL_MS = 2000;
const DONE_LASTS = 12_000;

interface Device {
  serial: string;
  model: string;
  state: "ready" | "unauthorized" | "offline";
  app: string | null;
}

/** A phone plugged in with USB debugging on that Orither's adb does not list. */
interface UsbPhone {
  path: string;
  name: string;
}

/** Another adb server, which may be the one holding such a phone. */
interface Server {
  pid: number;
  port: number;
  program: string;
  parent: string;
  age_secs: number;
  stoppable: boolean;
}

interface Found {
  adb: boolean;
  devices: Device[];
  held?: UsbPhone[];
  others?: Server[];
}

type Step = "download" | "install" | "confirm" | "link" | "helper" | "allow";

const STEP_WORDS: Record<Step, string> = {
  download: "Downloading the Android app…",
  install: "Installing Orither on the phone…",
  confirm: "Check your phone and confirm the install. If Play Protect asks, let it scan the app, then install.",
  link: "Tap Link on the phone to link it to this computer…",
  helper: "Starting Orither's helper on the phone…",
  allow: "Turning everything on…",
};

type Progress = { step: Step } | { done: string[]; advice?: string } | { error: string };

type Done = { serial: string; missing: string[]; advice?: string | null };

const TOUCH_ADVICE =
  "The phone lets a computer use its screen only with USB debugging (Security settings) on. Turn it on in Settings › Additional settings › Developer options (it needs a SIM card and a Xiaomi account), restart the phone, then choose Set up under Turn everything on over USB in Orither's settings.";

/** What a finished setup says: what Android kept off, and how to turn it on. */
function doneWords({ missing, advice }: { missing: string[]; advice?: string | null }): string {
  if (advice) return missing.length ? `${advice} Still off: ${missing.join(", ")}.` : advice;
  return missing.length ? `Android kept these off: ${missing.join(", ")}. Allow them in Orither on the phone.` : "";
}

let progress: Record<string, Progress> = {};
const listeners = new Set<() => void>();

function record(serial: string, next: Progress) {
  progress = { ...progress, [serial]: next };
  listeners.forEach((notify) => notify());
}

/** Setups under way or finished, by serial, kept while the window lives so they survive moving between screens. */
function useProgress(): Record<string, Progress> {
  const [current, setCurrent] = useState(progress);
  useEffect(() => {
    const update = () => setCurrent(progress);
    listeners.add(update);
    return () => void listeners.delete(update);
  }, []);
  return current;
}

/** Keeps the progress the computer reports, wherever setup is shown. */
function useRecording() {
  useNotice<{ serial: string; step: Step }>(ID, "progress", ({ serial, step }) => record(serial, { step }));
  useNotice<Done>(ID, "done", ({ serial, missing, advice }) => record(serial, { done: missing, advice: advice ?? undefined }));
  useNotice<{ serial: string; error: string }>(ID, "failed", ({ serial, error }) => record(serial, { error }));
}

/**
 * What adb sees, polled. A phone counts as held by another adb only once two looks in a row find
 * it so: just plugged in, it shows on USB a moment before any adb lists it.
 */
function useDevices(): Found | null {
  const [found, setFound] = useState<Found | null>(null);
  const before = useRef<Set<string>>(new Set());
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const look = async () => {
      const next = await call<Found>(ID, "devices").catch(() => null);
      if (!live) return;
      if (next) {
        const held = next.held ?? [];
        const steady = held.filter(({ path }) => before.current.has(path));
        before.current = new Set(held.map(({ path }) => path));
        setFound({ ...next, held: steady });
      }
      timer = setTimeout(look, POLL_MS);
    };
    void look();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);
  return found;
}

function DeviceRow({ device, invite }: { device: Device; invite?: string }) {
  const state = useProgress()[device.serial];
  const start = () => {
    record(device.serial, { step: "install" });
    void call(ID, "start", { serial: device.serial, invite }).catch((error: string) => record(device.serial, { error: String(error) }));
  };
  let words: string;
  let action = null;
  if (device.state === "unauthorized") {
    words = "Check your phone: allow USB debugging, with Always allow from this computer ticked.";
  } else if (device.state === "offline") {
    words = "Not ready yet. Unplug the phone and plug it in again.";
  } else if (!state) {
    words = device.app ? `Orither ${device.app} is on it.` : "Orither is not on it yet.";
    action = (
      <Button kind="primary" onClick={start}>
        Set up
      </Button>
    );
  } else if ("step" in state) {
    words = STEP_WORDS[state.step];
  } else if ("done" in state) {
    const left = doneWords({ missing: state.done, advice: state.advice });
    words = left ? `Set up. ${left}` : "Set up, with everything on.";
  } else {
    words = state.error;
    action = <Button onClick={start}>Try again</Button>;
  }
  const busy = state && "step" in state;
  return (
    <li className="usb-device" data-busy={busy || undefined} data-problem={(state && "error" in state) || undefined}>
      <Smartphone size={20} />
      <div>
        <strong>{device.model}</strong>
        <p>{words}</p>
      </div>
      {action}
    </li>
  );
}

/**
 * Setting up a phone over a USB cable: Orither installs or updates its app, links it unless
 * it is linked already, and turns everything on. `linked` words it for phones that are, such
 * as one linked with a code, which needs the cable once for its screen, apps and the rest.
 */
/** How long ago, in a few words. */
function ago(seconds: number): string {
  const [amount, unit] =
    seconds < 120 ? [1, "minute"] : seconds < 7200 ? [Math.round(seconds / 60), "minute"] : seconds < 172_800 ? [Math.round(seconds / 3600), "hour"] : [Math.round(seconds / 86_400), "day"];
  return amount === 1 ? `a ${unit}` : `${amount} ${unit}s`;
}

/** Who started a server, and when. One that runs on its own was started by whatever asked adb first. */
function startedBy({ parent, age_secs }: Server): string {
  const own = !parent || parent === "systemd" || parent === "init";
  return own ? `Running for ${ago(age_secs)}` : `Started by ${parent} ${ago(age_secs)} ago`;
}

/** Where a program lives, with the home folder as ~. */
function folderOf(program: string): string {
  return program.replace(/\/[^/]*$/, "").replace(/^\/home\/[^/]+/, "~") || program;
}

/**
 * A phone that is plugged in with USB debugging on, but that another adb server holds: only one
 * server can hold a phone, and Android Studio, scrcpy or a test may have left one running. Orither
 * says so, and stops the ones the person picks.
 */
function Held({ held, others }: { held: UsbPhone[]; others: Server[] }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    void work()
      .catch((failed: unknown) => setError(String(failed)))
      .finally(() => setBusy(false));
  };
  const stop = (pid: number) => run(() => call(ID, "stop-adb", { pid }));
  const stoppable = others.filter(({ stoppable }) => stoppable);
  const stopAll = () => run(async () => {
    for (const { pid } of stoppable) await call(ID, "stop-adb", { pid });
  });
  const names = held.map(({ name }) => name).join(", ");
  const it = held.length > 1 ? "them" : "it";
  return (
    <div className="usb-held" role="status">
      <p>
        <strong>
          {names} {held.length > 1 ? "are" : "is"} plugged in, but Orither can't reach {it}.
        </strong>{" "}
        {others.length
          ? `Another program's adb is holding ${it}. Stop it to let Orither in:`
          : `Something else may be holding ${it}: quit Android Studio, scrcpy or other tools that use adb, or start Orither's adb again.`}
      </p>
      {others.length > 0 && (
        <ul className="usb-servers">
          {others.map((server) => (
            <li key={server.pid}>
              <div>
                <strong>adb on port {server.port}</strong>
                <span className="dim">
                  {startedBy(server)}
                  {server.program.includes("/") && `, from ${folderOf(server.program)}`}
                </span>
              </div>
              {server.stoppable ? (
                <Button onClick={() => stop(server.pid)} disabled={busy}>
                  Stop
                </Button>
              ) : (
                <small className="dim usb-server-other">Another user's</small>
              )}
            </li>
          ))}
        </ul>
      )}
      <div className="usb-held-actions">
        {stoppable.length > 1 && (
          <Button onClick={stopAll} disabled={busy}>
            Stop all
          </Button>
        )}
        {others.length === 0 && (
          <Button onClick={() => run(() => call(ID, "restart-adb"))} disabled={busy}>
            Restart adb
          </Button>
        )}
      </div>
      {error && <p className="usb-held-error">{error}</p>}
    </div>
  );
}

export function UsbSetup({ invite, linked = false }: { invite?: string; linked?: boolean }) {
  useRecording();
  const found = useDevices();
  if (!found || !found.adb) return null;
  const { devices } = found;
  const held = found.held ?? [];
  return (
    <div className="usb-setup" data-linked={linked || undefined}>
      <div className="usb-head">
        <Usb size={18} />
        <strong>{linked ? "Turn everything on over USB" : "Set up over USB"}</strong>
        {!linked && <span className="usb-easiest">Easiest</span>}
      </div>
      {held.length > 0 && <Held held={held} others={found.others ?? []} />}
      {devices.length === 0 ? (
        held.length > 0 ? null : (
        <ol className="usb-steps">
          <li>
            On the phone, turn on <b>USB debugging</b>: tap <b>Build number</b> seven times in <b>Settings › About phone</b>, then find
            USB debugging in <b>Developer options</b>.
          </li>
          <li>Connect the phone to this computer with a USB cable, and allow this computer when the phone asks.</li>
        </ol>
        )
      ) : (
        <ul className="usb-devices">
          {devices.map((device) => (
            <DeviceRow key={device.serial} device={device} invite={invite} />
          ))}
        </ul>
      )}
      <p className="dim usb-note">
        {linked
          ? "A phone linked with a code needs this once for its screen, apps, messages and the rest. Orither also brings its app on the phone up to date."
          : "Orither installs its app on the phone, links it and turns everything on. Nothing to download on the phone."}
      </p>
    </div>
  );
}

/** Keeps the setup's progress, and shows the steps that happen after the phone links as toasts in the main window. */
function Ambient() {
  useRecording();
  useNotice<{ serial: string; step: Step }>(ID, "progress", ({ serial, step }) => {
    if (step === "helper" || step === "allow") announce({ id: `${ID}-${serial}`, icon: Usb, title: "Setting up your phone", detail: STEP_WORDS[step] });
  });
  useNotice<Done>(ID, "done", ({ serial, missing, advice }) => {
    announce({
      id: `${ID}-${serial}`,
      icon: CircleCheck,
      title: "Your phone is set up",
      detail: doneWords({ missing, advice }) || "Everything is on.",
      // Advice takes reading and doing, so it stays until dismissed.
      lasts: advice ? undefined : DONE_LASTS,
    });
  });
  useNotice<{ serial: string; error: string }>(ID, "failed", ({ serial, error }) => {
    announce({ id: `${ID}-${serial}`, icon: TriangleAlert, title: "Setting up your phone stopped", detail: error, tone: "problem" });
  });
  // A Xiaomi, Redmi or POCO phone shows its screen but refuses the computer's clicks until a setting is on.
  useNotice<{ phone: string }>("screen", "touch", ({ phone }) => {
    announce({ id: `touch-${phone}`, icon: MousePointerClick, title: `Clicks don't reach ${phone}`, detail: TOUCH_ADVICE, tone: "problem" });
  });
  useEffect(() => () => Object.keys(progress).forEach((serial) => dismiss(`${ID}-${serial}`)), []);
  return null;
}

export const setupFeature: Feature = { id: ID, title: "Set up", icon: Usb, Ambient };
