import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { Bell, Download, MousePointer2, Plus, Power, Settings as Gear } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useState } from "react";

import type { Feature } from "../../core/feature";
import { call, select, unpair, useNotice, usePeers, usePhone, type PeerStatus } from "../../core/link";
import { ease, timing } from "../../core/motion";
import { Button, PhoneMark, Toggle, when } from "../../ui/kit";
import { AiSettings } from "../ai";
import { routeWords } from "../../ui/Orrery";
import { Pair } from "../../ui/Pair";
import { UsbSetup } from "../setup";
import { UpdatesPane, useUpdates } from "../updates";
import { WhatsAppSettings } from "../whatsapp/Settings";
import "./settings.css";

function Autostart() {
  const [on, setOn] = useState(false);
  useEffect(() => void isEnabled().then(setOn, () => {}), []);
  return (
    <div className="option">
      <Power size={18} />
      <strong>Start with this computer</strong>
      <p>Orither waits in the tray, so your phones stay linked.</p>
      <Toggle on={on} label="Start with this computer" onChange={(next) => void (next ? enable() : disable()).then(() => setOn(next))} />
    </div>
  );
}

function PhoneNotifications() {
  const [on, setOn] = useState(true);
  useEffect(() => void call<{ enabled: boolean }>("notifications", "state").then((state) => setOn(state.enabled), () => {}), []);
  return (
    <div className="option">
      <Bell size={18} />
      <strong>Show phone notifications as this computer's</strong>
      <p>They pop up like any other, and a click opens the app in a window.</p>
      <Toggle on={on} label="Show phone notifications" onChange={(next) => void call("notifications", "enable", { on: next }).then(() => setOn(next))} />
    </div>
  );
}

/** `asks` is false where the computer lets the phone in without asking, as Windows does. */
type RemoteState = { supported: boolean; active: boolean; asks?: boolean };

function RemoteControl() {
  const [state, setState] = useState<RemoteState>();
  useEffect(() => void call<RemoteState>("input", "state").then(setState, () => {}), []);
  useNotice<RemoteState>("input", "state", setState, { everyPhone: true });
  if (!state) return null;
  return (
    <div className="option">
      <MousePointer2 size={18} />
      <strong>Trackpad and keyboard from the phone</strong>
      <p>
        {!state.supported
          ? "This desktop doesn't let other programs control it yet."
          : state.active
            ? "A phone is controlling this computer now."
            : state.asks === false
              ? "Open Trackpad in Orither on the phone. Programs run as administrator ignore it."
              : "Open Trackpad in Orither on the phone. This computer asks once whether to allow it."}
      </p>
      <span className="settings-state" data-on={state.active}>
        {state.active ? "In use" : "Ready"}
      </span>
    </div>
  );
}

/** The app on a linked phone, as the computer's `setup.phone-app` says. `installed` is null for versions that do not say. */
interface PhoneApp {
  installed: string | null;
  ours: string;
  outdated: boolean;
  updating: boolean;
}

const UPDATE_STEPS: Record<string, string> = {
  download: "Getting the app…",
  send: "Sending it to the phone…",
  install: "Installing it…",
  restart: "Waiting for the phone to come back…",
};

/** The phone's app version, and updating it to this computer's over the link, with or without a cable. */
function usePhoneApp(phone: PeerStatus) {
  const [app, setApp] = useState<PhoneApp>();
  const [step, setStep] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const load = useCallback(() => {
    if (!phone.online) return;
    call<PhoneApp>("setup", "phone-app", { peer: phone.id }).then(
      (found) => {
        setApp(found);
        if (found.updating) setStep((now) => now ?? "install");
      },
      () => setApp(undefined),
    );
  }, [phone.id, phone.online]);
  useEffect(load, [load]);
  const mine = (body: { peer: string }) => body.peer === phone.id;
  // Looked at again each time the phone connects, as after an update by other means.
  useNotice<PhoneApp & { peer: string }>("setup", "phone-app", (body) => {
    if (mine(body)) setApp(body);
  }, { everyPhone: true });
  useNotice<{ peer: string; step: string }>("setup", "updating", (body) => {
    if (!mine(body)) return;
    setStep(body.step);
    setProblem(undefined);
  }, { everyPhone: true });
  useNotice<{ peer: string }>("setup", "updated", (body) => {
    if (!mine(body)) return;
    setStep(undefined);
    load();
  }, { everyPhone: true });
  useNotice<{ peer: string; error: string }>("setup", "update-failed", (body) => {
    if (!mine(body)) return;
    setStep(undefined);
    setProblem(body.error);
    load();
  }, { everyPhone: true });
  const update = () => {
    setProblem(undefined);
    setStep("download");
    call("setup", "update", { peer: phone.id }).catch((error: string) => {
      setStep(undefined);
      setProblem(error);
    });
  };
  return { app, step, problem, update };
}

function PhoneRow({ phone, focused }: { phone: PeerStatus; focused: boolean }) {
  const [armed, setArmed] = useState(false);
  const { app, step, problem, update } = usePhoneApp(phone);
  const version = app?.installed ? ` · Orither ${app.installed}` : "";
  return (
    <motion.li className="settings-phone" layout="position" exit={{ opacity: 0, transition: timing.popOut }}>
      <PhoneMark phone={phone} focused={focused} size={30} />
      <div>
        <strong>{phone.device.name}</strong>
        <p className="dim">
          {routeWords(phone)} · linked {when(phone.paired_at * 1000)}
          {version}
        </p>
        {step && <p className="settings-phone-step">{UPDATE_STEPS[step] ?? "Updating…"}</p>}
        {problem && <p className="settings-phone-problem">{problem}</p>}
      </div>
      <div className="settings-phone-actions">
        {phone.online && app?.outdated && !step && (
          <Button onClick={update} title={`Installs Orither ${app.ours} on the phone, over the cable or with none`}>
            <Download size={15} />
            {app.installed ? `Update to ${app.ours}` : "Update the app"}
          </Button>
        )}
        {!focused && (
          <Button kind="quiet" onClick={() => select(phone.id)}>
            Show
          </Button>
        )}
        {armed ? (
          <Button kind="danger" onClick={() => void unpair(phone.id)} onBlur={() => setArmed(false)} autoFocus>
            Unlink {phone.device.name}
          </Button>
        ) : (
          <Button onClick={() => setArmed(true)}>Unlink</Button>
        )}
      </div>
    </motion.li>
  );
}

function Page() {
  const phones = usePeers() ?? [];
  const focused = usePhone();
  const [linking, setLinking] = useState(false);
  const version = useUpdates()?.current;
  return (
    <div className="settings">
      <section className="pane settings-group">
        <div className="pane-head">
          <h2>Phones</h2>
          <span className="spacer" />
          <Button onClick={() => setLinking(true)}>
            <Plus size={15} />
            Link another phone
          </Button>
        </div>
        <ul className="settings-phones">
          <AnimatePresence initial={false}>
            {phones.map((phone) => (
              <PhoneRow key={phone.id} phone={phone} focused={phone.id === focused?.id} />
            ))}
          </AnimatePresence>
        </ul>
        {phones.length > 0 && !linking && <UsbSetup linked />}
      </section>
      <section className="pane settings-group">
        <div className="pane-head">
          <h2>This computer</h2>
        </div>
        <div className="settings-options">
          <PhoneNotifications />
          <RemoteControl />
          <Autostart />
        </div>
      </section>
      <WhatsAppSettings />
      <AiSettings />
      <UpdatesPane />
      <p className="settings-about dim">{version ? `Orither ${version}, free` : "Free"} software under the GNU General Public License, version 3 or later.</p>
      <AnimatePresence>
        {linking && (
          <motion.div
            className="settings-pair"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1, transition: { duration: 0.2, ease: ease.out } }}
            exit={{ opacity: 0, transition: { duration: 0.15, ease: ease.out } }}
          >
            <Pair onClose={() => setLinking(false)} />
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

export const settings: Feature = { id: "settings", title: "Settings", icon: Gear, Page };
