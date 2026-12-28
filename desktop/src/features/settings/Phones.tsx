import { ChevronRight, Plus } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import { call, diagnose, routeWords, select, unpair, useCall, useHere, useNotice, usePeers, usePhone, useRemoved, type PeerStatus } from "../../core/link";
import { useNav } from "../../core/nav";
import { AccessBones, AccessList } from "../../ui/Access";
import { Button, bytes, Dialog, Group, Option, when } from "../../ui/kit";
import { menuOf } from "../../ui/Menu";
import { phoneEntries } from "../../ui/phoneEntries";
import { LineBone } from "../../ui/Skeleton";
import { DevicePicture } from "../devices/DevicePicture";
import { editLook } from "../devices/editing";
import { besides, lookOf } from "../devices/look";
import { BrandMark } from "../devices/Mark";
import { FirewallNotice } from "../firewall/FirewallNotice";
import { ScreensAllowed } from "../screens";
import { notReady, type Device } from "./devices";
import { NotReady } from "./MakeReady";
import { Setting } from "./Setting";

interface About {
  model: string;
  android: string;
  storage: { free: number; total: number };
}

/** The app on a linked phone, as the computer's `setup.phone-app` says. `installed` is null for versions that do not say. */
interface PhoneApp {
  installed: string | null;
  ours: string;
  outdated: boolean;
  /** The phone has the newer one. */
  newer?: boolean;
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
  const [asking, setAsking] = useState(phone.online);
  const [step, setStep] = useState<string>();
  /** How much of the app is on the phone, while it is sent. */
  const [percent, setPercent] = useState<number>();
  const [problem, setProblem] = useState<string>();
  const load = useCallback(() => {
    if (!phone.online) return;
    call<PhoneApp>("setup", "phone-app", { peer: phone.id }).then(
      (found) => {
        setApp(found);
        if (found.updating) setStep((now) => now ?? "install");
      },
      () => setApp(undefined),
    ).finally(() => setAsking(false));
  }, [phone.id, phone.online]);
  useEffect(load, [load]);
  /** Hears what the computer says about this phone's app only. */
  const useMine = <T extends { peer: string }>(method: string, then: (body: T) => void) => useNotice<T>("setup", method, (body) => void (body.peer === phone.id && then(body)), { everyPhone: true });
  // Looked at again each time the phone connects, as after an update by other means.
  useMine<PhoneApp & { peer: string }>("phone-app", setApp);
  useMine<{ peer: string; step: string; percent?: number }>("updating", (body) => {
    setStep(body.step);
    setPercent(body.percent);
    setProblem(undefined);
  });
  useMine("updated", () => {
    setStep(undefined);
    load();
  });
  useMine<{ peer: string; error: string }>("update-failed", (body) => {
    setStep(undefined);
    setProblem(body.error);
    load();
  });
  const update = () => {
    setProblem(undefined);
    setStep("download");
    call("setup", "update", { peer: phone.id }).catch((error: unknown) => {
      setStep(undefined);
      setProblem(String(error));
    });
  };
  return { app, asking: asking && phone.online, step, percent, problem, update };
}

/** Said while an update goes through a relay, or could: about 50 KB a second make it long. */
const SLOW = "This connection is slow: the update takes 20 minutes or more. With the cable or on the same Wi\u2011Fi it takes half a minute.";
const HALF_DONE = "If it stops halfway, the phone keeps the version it has.";

function AppVersion({ phone, removed }: { phone: PeerStatus; removed: boolean }) {
  const { app, asking, step, percent, problem, update } = usePhoneApp(phone);
  const { go } = useNav();
  const version = removed ? "It was removed. Setting the phone up again puts it back." : app?.installed ? `Version ${app.installed}` : app ? "An older version" : "Shows when the phone is connected";
  const words = step ? [UPDATE_STEPS[step] ?? "Updating…", percent && `${percent}%`].filter(Boolean).join(" ") : app?.newer ? `${version}, newer than this computer's ${app.ours}. Update Orither here.` : removed ? version : app && !app.outdated ? `${version}, up to date` : app ? `${version}. This computer has ${app.ours}.` : version;
  const slow = phone.route !== "relay" ? undefined : step === "send" ? `${SLOW} ${HALF_DONE}` : !step && app?.outdated ? SLOW : undefined;
  const said = slow ? (
    <>
      {words}
      <br />
      {slow}
    </>
  ) : (
    words
  );
  return (
    <Option title="Orither on the phone" detail={problem ? <span className="problem">{problem}</span> : asking && !app && !step && !removed ? <LineBone wide="11rem" /> : said}>
      {removed ? <Button onClick={() => go("link/cable")}>Set it up again</Button> : step ? <span className="waiting" aria-label="Updating" /> : app?.newer ? <Button onClick={() => go("settings/updates")}>Look for the update</Button> : app?.outdated && phone.online && <Button onClick={update}>Update</Button>}
    </Option>
  );
}

const TIMES = 3;
/** How long the phone has for all of them. One that hangs would hold the button for minutes. */
const WITHIN = 5_000;

/** How the phone is reached, and a check of how fast it answers and of what is in the way. */
function Connection({ phone, removed }: { phone: PeerStatus; removed: boolean }) {
  const [result, setResult] = useState<string>();
  const [checking, setChecking] = useState(false);
  useEffect(() => setResult(undefined), [phone.route, phone.online, removed]);
  const check = async () => {
    setChecking(true);
    const started = performance.now();
    const answers = async () => {
      for (let time = 0; time < TIMES; time++) await call("system", "battery", {}, phone.id);
      return `The phone answers in ${Math.max(1, Math.round((performance.now() - started) / TIMES))} ms.`;
    };
    const inTime = Promise.race([answers(), new Promise<undefined>((give) => setTimeout(give, WITHIN))]);
    const [time, found] = await Promise.all([inTime.catch(() => undefined), diagnose(phone.id).catch(String)]);
    if (typeof found === "string") setResult(found);
    // The way there is open, and still nothing came back.
    else if (found.ok && !time) setResult("The phone is connected but did not answer. Unlock it and check again.");
    else setResult(found.reason === "fine" ? time : [time, found.title, found.advice].filter(Boolean).join(" "));
    setChecking(false);
  };
  const away = "Orither connects by itself. If it does not, open Orither on the phone and see that both devices are online.";
  return (
    <Option title={routeWords(phone)} detail={result ?? (removed ? "Orither is not on this phone any more." : !phone.online ? away : phone.route === "nearby" ? "Bluetooth is slow: pictures, sound and the screen wait for Wi-Fi." : undefined)}>
      <Button onClick={() => void check()} disabled={checking}>
        {checking ? "Checking…" : "Check the connection"}
      </Button>
    </Option>
  );
}

function PhonePage({ phone }: { phone: PeerStatus }) {
  const { go } = useNav();
  const focused = usePhone();
  const removed = useRemoved(phone);
  const about = useCall<About>("system", "about", {}, phone.id);
  const devices = useHere<Device[]>("hardware", "devices");
  const [asking, setAsking] = useState(false);
  const look = lookOf(phone.looks);
  const what = besides(phone.device.name, look);
  const facts = about.data && [what, `Android ${about.data.android}`, `${bytes(about.data.storage.free)} free of ${bytes(about.data.storage.total)}`].filter(Boolean).join(" · ");
  return (
    <>
      <header className="settings-head phone-head" {...menuOf(phone.device.name, () => phoneEntries(phone, go))}>
        <DevicePicture phone={phone} size={160} snug />
        <div>
          <h2 className="selectable">{phone.device.name}</h2>
          <p className="num" data-long={phone.online && what !== ""}>
            {/* A drawing has it on its screen. */}
            {look.picture && <BrandMark brand={look.brand} maker={look.maker} size={15} />}
            {facts ?? [what, `Linked ${when(phone.paired_at * 1000)}`].filter(Boolean).join(" · ")}
          </p>
          <Button onClick={() => editLook(phone.id)}>Change name and picture</Button>
        </div>
      </header>
      <Group title="Connection">
        <Connection phone={phone} removed={removed} />
        <AppVersion phone={phone} removed={removed} />
        {phone.id !== focused?.id && (
          <Option title="Show this phone in the window" detail={`Now it shows ${focused?.device.name}.`}>
            <Button onClick={() => void select(phone.id)}>Show</Button>
          </Option>
        )}
      </Group>
      {!devices.data && devices.loading ? <AccessBones /> : <AccessList phone={phone} notHere={notReady(devices.data).map(({ id }) => id)} />}
      <NotReady devices={devices} />
      <Group>
        <ScreensAllowed peer={phone.id} />
        <Option title="Go through the setup again" detail="With the cable. It turns on what is missing, and leaves the rest as it is.">
          <Button onClick={() => go("link/cable")}>Open</Button>
        </Option>
        <Option title="Unlink this phone" detail="It and this computer forget each other.">
          <Button onClick={() => setAsking(true)}>Unlink</Button>
        </Option>
      </Group>
      <Dialog open={asking} onClose={() => setAsking(false)} title={`Unlink ${phone.device.name}?`}>
        <p>This computer forgets the phone, and the phone forgets this computer. Nothing on the phone is deleted. To use it here again, plug it in and link it again.</p>
        <div className="dialog-actions">
          <Button onClick={() => setAsking(false)} data-autofocus>
            Keep
          </Button>
          <Button
            kind="danger"
            onClick={() => {
              setAsking(false);
              go("settings/phones", true);
              void unpair(phone.id);
            }}
          >
            Unlink
          </Button>
        </div>
      </Dialog>
    </>
  );
}

/** Every linked phone, each with a page of its own. */
export function PhoneSettings({ id }: { id: string }) {
  const { go } = useNav();
  const phones = usePeers() ?? [];
  const phone = phones.find((one) => one.id === id);
  if (phone) return <PhonePage key={phone.id} phone={phone} />;
  return (
    <>
      <FirewallNotice />
      <Group>
        {phones.map((one) => (
          <button key={one.id} type="button" className="option phone-option" onClick={() => go(`settings/phones/${one.id}`)} {...menuOf(one.device.name, () => phoneEntries(one, go))}>
            <DevicePicture phone={one} size={40} dot />
            <strong>{one.device.name}</strong>
            <p>{[besides(one.device.name, lookOf(one.looks)), routeWords(one)].filter(Boolean).join(" · ")}</p>
            <ChevronRight size={16} className="dim" />
          </button>
        ))}
      </Group>
      <Group>
        <Setting id="link-phone" detail="As many as you like. They show side by side here.">
          <Button onClick={() => go("link")}>
            <Plus size={15} />
            Link
          </Button>
        </Setting>
      </Group>
    </>
  );
}
