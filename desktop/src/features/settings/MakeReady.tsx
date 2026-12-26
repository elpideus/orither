import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

import { call, useAgainInFront, useNotice, type Remote } from "../../core/link";
import { Button, Group, Option } from "../../ui/kit";
import { canBeReady, getFor, notReady, type Device } from "./devices";
import { settings } from "./registry";

/** Keeps the phone's sound and camera as they are now, changes one of them, and keeps why that did not work. */
export function useDevices(devices: Remote<Device[]>) {
  // One can go away while the page is open: stopped on the phone, or turned off from the tray.
  useNotice("hardware", "changed", () => devices.reload());
  // What it still needed may be on this computer now.
  useAgainInFront(devices);
  const [busy, setBusy] = useState<string>();
  const [problem, setProblem] = useState<{ id: string; words: string }>();
  const ask = async (method: "set" | "setup", id: Device["id"], body: object = {}) => {
    setBusy(id);
    setProblem(undefined);
    await call("hardware", method, { id, ...body }).catch((error: unknown) => setProblem({ id, words: String(error) }));
    setBusy(undefined);
    devices.reload();
  };
  return { busy, problem, ask };
}

/** The button that leads to what a device still needs on this computer, where one can. */
export function MakeReady({ device, busy, onSetUp }: { device: Device; busy: boolean; onSetUp: () => void }) {
  const get = getFor(device);
  if (get) return <Button onClick={() => void invoke("plugin:opener|open_url", { url: get })}>Get VB-CABLE</Button>;
  return (
    <Button onClick={onSetUp} disabled={busy}>
      {busy ? "Setting up…" : "Set up"}
    </Button>
  );
}

/** What of the phone's sound and camera this computer is not ready for, and the way there. */
export function NotReady({ devices }: { devices: Remote<Device[]> }) {
  const { busy, problem, ask } = useDevices(devices);
  const missing = notReady(devices.data);
  if (missing.length === 0) return null;
  return (
    <Group title="Not ready on this computer yet">
      {missing.map((device) => (
        <Option key={device.id} title={settings[device.id].title} detail={problem?.id === device.id ? <span className="problem">{problem.words}</span> : device.blocked}>
          {canBeReady(device) && <MakeReady device={device} busy={busy === device.id} onSetUp={() => void ask("setup", device.id)} />}
        </Option>
      ))}
    </Group>
  );
}
