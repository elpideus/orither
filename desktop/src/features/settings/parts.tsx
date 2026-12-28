import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { useEffect, useState } from "react";

import { call, useCall, useNotice, usePhone } from "../../core/link";
import { useSetting } from "../../core/settings";
import { Button, Group, Keys, Option, Toggle } from "../../ui/kit";
import { Logo } from "../../ui/Logo";
import { OptionBones, SwitchBone } from "../../ui/Skeleton";
import { viewScreen, useScreenOff } from "../apps/screen";
import { useIntegrated } from "../apps/shared";
import { MicrophoneSettings, TalkSwitch } from "../calls/SoundSwitch";
import { useCallSound, type Audio } from "../calls/state";
import { useClipboard } from "../clipboard";
import { useUpdates } from "../updates";
import { canBeReady, wordsOn, type Device } from "./devices";
import { MakeReady, useDevices } from "./MakeReady";
import { Setting } from "./Setting";

export function General() {
  const [starts, setStarts] = useState<boolean>();
  const [collapsed, setCollapsed] = useSetting("sidebar.collapsed", false);
  const { state, share } = useClipboard();
  useEffect(() => void isEnabled().then(setStarts, () => setStarts(false)), []);
  return (
    <Group>
      <Setting id="autostart" detail="Orither waits in the tray, so your phones stay connected.">
        {starts === undefined ? <SwitchBone /> : <Toggle on={starts} label="Start with this computer" onChange={(on) => void (on ? enable() : disable()).then(() => setStarts(on))} />}
      </Setting>
      <Setting id="clipboard" detail="Copy on one device, paste on the other.">
        {state.loading && !state.data ? <SwitchBone /> : <Toggle on={state.data?.enabled ?? false} label="Share the clipboard" disabled={!state.data} onChange={share} />}
      </Setting>
      <Setting id="sidebar-names" detail="A narrow window shows icons only, whatever you choose.">
        <Toggle on={!collapsed} label="Show names in the sidebar" onChange={(on) => setCollapsed(!on)} />
      </Setting>
    </Group>
  );
}

export function Notifications() {
  const [on, setOn] = useState<boolean>();
  useEffect(() => void call<{ enabled: boolean }>("notifications", "state").then((state) => setOn(state.enabled), () => setOn(true)), []);
  return (
    <Group>
      <Setting id="phone-notifications" detail="They pop up like this computer's own, and a click opens the app in a window.">
        {on === undefined ? <SwitchBone /> : <Toggle on={on} label="Show phone notifications on this computer" onChange={(next) => void call("notifications", "enable", { on: next }).then(() => setOn(next))} />}
      </Setting>
    </Group>
  );
}

export function AppsAndScreen() {
  const phone = usePhone();
  const [integrated, setIntegrated] = useIntegrated();
  const [dark, setDark] = useScreenOff();
  return (
    <Group>
      <Setting id="window-apps" detail="Each app gets a window of its own. Off, apps open on the phone.">
        <Toggle on={integrated} label="Open phone apps in windows here" onChange={setIntegrated} />
      </Setting>
      <Setting id="screen-off" detail="While its screen shows here, the phone itself stays dark.">
        <Toggle on={dark} label="Keep the phone's screen off" onChange={setDark} />
      </Setting>
      <Option title="View and control the whole screen">
        <Button onClick={() => void viewScreen()} disabled={!phone?.online}>
          View screen
        </Button>
      </Option>
    </Group>
  );
}

export function SoundAndCamera() {
  const phone = usePhone();
  const devices = useCall<Device[]>("hardware", "devices");
  const { busy, problem, ask } = useDevices(devices);
  if (!devices.data && devices.loading && !devices.away) return <OptionBones of={[[1, "switch"], [1, "switch"], [1, "switch"]]} />;
  if (!devices.data) return <p className="dim">{phone?.online ? devices.error : `This shows once ${phone?.device.name} is connected.`}</p>;
  return (
    <Group>
      {devices.data.map((device) => {
        const { id, on, blocked } = device;
        return (
          <Setting key={id} id={id} detail={problem?.id === id ? <span className="problem">{problem.words}</span> : wordsOn(device)}>
            {canBeReady(device) ? (
              <MakeReady device={device} busy={busy === id} onSetUp={() => void ask("setup", id)} />
            ) : (
              <Toggle on={on} label={`Phone as ${id}`} disabled={blocked !== null || devices.away || busy === id} onChange={(next) => void ask("set", id, { on: next })} />
            )}
          </Setting>
        );
      })}
    </Group>
  );
}

/** `asks` is false where the computer lets the phone in without asking, as Windows does. */
interface Remote {
  supported: boolean;
  /** Why not, where the computer knows. */
  why?: string | null;
  active: boolean;
  asks?: boolean;
}

export function KeyboardAndTrackpad() {
  const [state, setState] = useState<Remote>();
  useEffect(() => void call<Remote>("input", "state").then(setState, () => {}), []);
  useNotice<Remote>("input", "state", setState, { everyPhone: true });
  if (!state) return <OptionBones of={[[1, "none"]]} />;
  const how = state.asks === false ? "Open Trackpad in Orither on the phone. Programs run as administrator ignore it." : "Open Trackpad in Orither on the phone. This computer asks once whether to allow it.";
  return (
    <Group>
      <Setting id="trackpad" detail={!state.supported ? (state.why ?? "This desktop does not let other programs control it.") : state.active ? "A phone is controlling this computer now." : how}>
        {state.active ? "In use" : state.supported ? "Ready" : "Not available"}
      </Setting>
    </Group>
  );
}

const BLUETOOTH: Partial<Record<Audio["state"], string>> = {
  "no-bluetooth": "This computer's Bluetooth is off or missing.",
  "unknown-phone": "The phone has not been seen over Bluetooth yet.",
  unpaired: "Carries calls when Wi-Fi and the internet cannot. Pair the phone once.",
  pairing: "See that both devices show the same code, and confirm on both.",
  disconnected: "Paired. It carries calls when Wi-Fi and the internet cannot.",
  connecting: "Connecting…",
  connected: "Calls go over Bluetooth now.",
};

export function Calls() {
  const phone = usePhone();
  const sound = useCallSound(phone?.id);
  if (sound === undefined) return <OptionBones of={[[2, "places"], [1, "none"]]} />;
  if (!sound) return <p className="dim">This shows once {phone?.device.name} is connected.</p>;
  const bluetooth = BLUETOOTH[sound.state];
  return (
    <Group>
      <Setting id="call-sound" detail={sound.can ? "For calls you answer or dial here. One you take on the phone stays there until you choose Computer in it." : (sound.detail ?? "Calls stay on your phone.")}>
        {sound.can ? <TalkSwitch sound={sound} /> : sound.why === "microphone" ? <MicrophoneSettings /> : "On the phone"}
      </Setting>
      {bluetooth && (
        <Setting id="call-bluetooth" detail={sound.can && sound.detail ? sound.detail : bluetooth}>
          {sound.state === "unpaired" && <Button onClick={sound.pair}>Pair</Button>}
          {(sound.state === "pairing" || sound.state === "connecting") && <span className="waiting" aria-label={BLUETOOTH[sound.state]} />}
        </Setting>
      )}
    </Group>
  );
}

const SHORTCUTS: [string, string][] = [
  ["Search everything", "Ctrl K"],
  ["Open what is chosen", "↵"],
  ["Open an app in the other place", "Alt ↵"],
  ["Go to a page", "Ctrl 1–8"],
  ["Settings", "Ctrl ,"],
  ["Back and forward", "Alt ←→"],
];

export function About() {
  const version = useUpdates()?.current;
  const [problem, setProblem] = useState<string>();
  const openLog = () => {
    setProblem(undefined);
    call("logs", "open").catch((error: unknown) => setProblem(String(error)));
  };
  return (
    <>
      <header className="settings-about">
        <Logo size={40} />
        <div>
          <h2>Orither {version}</h2>
          <p className="dim">Your phone, on your computer.</p>
        </div>
      </header>
      <Group>
        <Option title="Free software" detail="Under the GNU General Public License, version 3 or later. You may use, study, share and change it." />
        <Option title="Your data" detail="It goes from your phone to your computer, encrypted. There is no account and no server that keeps it." />
        <Option title="Other names" detail="Orither is not affiliated with WhatsApp, Google or Microsoft." />
      </Group>
      <Group title="Help">
        <Setting id="log" detail={problem ? <span className="problem">{problem}</span> : "Orither writes down what goes wrong. Send it along when you ask for help."}>
          <Button onClick={openLog}>Open log folder</Button>
        </Setting>
      </Group>
      <Group title="Keyboard">
        <Setting id="shortcuts" detail="On Home, typing starts a search by itself." />
        {SHORTCUTS.map(([what, keys]) => (
          <Option key={what} title={what}>
            <Keys>{keys}</Keys>
          </Option>
        ))}
      </Group>
    </>
  );
}
