import { ArrowUpCircle, RotateCcw, TriangleAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { Feature } from "../../core/feature";
import { announce, dismiss } from "../../core/island";
import { call, useNotice } from "../../core/link";
import { Button, Group, Option, Toggle, when } from "../../ui/kit";
import { OptionBones } from "../../ui/Skeleton";
import { Setting } from "../settings/Setting";
import { points } from "./notes";
import "./updates.css";

const ID = "updates";

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "installing" | "failed";

export interface UpdateStatus {
  current: string;
  phase: Phase;
  release: { version: string; notes: string | null; date: number | null; page: string } | null;
  progress: { done: number; total: number | null } | null;
  checked: number | null;
  error: string | null;
  auto: boolean;
  manual: string | null;
  asks_password: boolean;
}

let latest: UpdateStatus | null = null;
const listeners = new Set<(status: UpdateStatus) => void>();

function publish(status: UpdateStatus) {
  latest = status;
  listeners.forEach((notify) => notify(status));
}

function ask(method: string, body: object = {}) {
  return call<UpdateStatus>(ID, method, body).then(publish, () => {});
}

/** Where Orither's updates stand, as the computer reports it. */
export function useUpdates(): UpdateStatus | null {
  const [status, setStatus] = useState(latest);
  useEffect(() => {
    listeners.add(setStatus);
    if (!latest) void ask("status");
    return () => void listeners.delete(setStatus);
  }, []);
  useNotice<UpdateStatus>(ID, "status", publish);
  return status;
}

export const updates = {
  check: () => ask("check"),
  download: () => ask("download"),
  install: () => ask("install"),
  open: () => ask("open"),
  auto: (on: boolean) => ask("auto", { on }),
};

function percent({ done, total }: { done: number; total: number | null }) {
  return total ? Math.min(100, Math.round((done / total) * 100)) : null;
}

/** One line on where things stand. */
function headline(status: UpdateStatus): string {
  const version = status.release?.version;
  switch (status.phase) {
    case "idle":
      return "Checks for new versions shortly after Orither starts.";
    case "checking":
      return "Checking for a new version…";
    case "current":
      return status.checked ? `Up to date. Checked ${when(status.checked)}.` : "Up to date.";
    case "available":
      return status.manual ? `Orither ${version} is out.` : `Orither ${version} is available.`;
    case "downloading": {
      const done = status.progress ? percent(status.progress) : null;
      return done === null ? `Downloading Orither ${version}…` : `Downloading Orither ${version}, ${done}%`;
    }
    case "ready":
      return `Orither ${version} is ready. Restart to finish updating.`;
    case "installing":
      return `Installing Orither ${version}…`;
    case "failed":
      return status.error ?? "Something went wrong.";
  }
}

function Notes({ notes }: { notes: string }) {
  return (
    <ul className="update-notes selectable">
      {points(notes).map((point, index) => (
        <li key={index}>
          {point.map(({ text, address }, part) =>
            address ? (
              // Opens in the browser: the opener plugin takes every click on a web address.
              <a key={part} href={address} target="_blank" rel="noreferrer" draggable={false}>
                {text}
              </a>
            ) : (
              text
            ),
          )}
        </li>
      ))}
    </ul>
  );
}

function Action({ status: { phase, manual } }: { status: UpdateStatus }) {
  if (phase === "ready")
    return (
      <Button kind="primary" onClick={() => void updates.install()}>
        Restart to update
      </Button>
    );
  if (phase === "available")
    return manual ? (
      <Button onClick={() => void updates.open()}>Get it on GitHub</Button>
    ) : (
      <Button kind="primary" onClick={() => void updates.download()}>
        Download
      </Button>
    );
  return (
    <Button onClick={() => void updates.check()} disabled={phase === "checking" || phase === "downloading" || phase === "installing"}>
      Check now
    </Button>
  );
}

/** Orither's own version, what a new one brings, and whether it comes by itself. */
export function UpdateSettings() {
  const status = useUpdates();
  if (!status) return <OptionBones of={[[1, "button"], [1, "switch"]]} />;
  const { phase, release, progress, error } = status;
  const fresh = release && ["available", "downloading", "ready", "installing"].includes(phase);
  const problem = phase === "failed" || (phase === "ready" && error);
  return (
    <>
      <Group>
        <Setting
          id="update-check"
          title={`Orither ${status.current}`}
          detail={
            <>
              <span className={phase === "failed" ? "problem" : undefined}>{headline(status)}</span>
              {phase === "downloading" && progress && <progress value={progress.total ? progress.done / progress.total : undefined} max={1} aria-label="Download" />}
              {problem && phase === "ready" && <span className="problem"> {error}</span>}
            </>
          }
        >
          <Action status={status} />
        </Setting>
        {status.manual ? (
          <Option title="Updates by hand" detail={status.manual} />
        ) : (
          <Setting
            id="update-auto"
            detail={`They install when you restart Orither, or the next time it starts with this computer${status.asks_password ? ". Installing asks for your password" : ""}.`}
          >
            <Toggle on={status.auto} label="Download updates by itself" onChange={(on) => void updates.auto(on)} />
          </Setting>
        )}
      </Group>
      {fresh && (
        <Group title={`New in ${release.version}`} note={release.date ? `Released ${when(release.date)}` : undefined}>
          {release.notes ? <Notes notes={release.notes} /> : <Option title="No notes for this release" />}
          <Option title="The whole release on GitHub">
            <Button onClick={() => void updates.open()}>Open</Button>
          </Option>
        </Group>
      )}
    </>
  );
}

/** Says so once an update is ready, with a button that installs it. */
function Ambient() {
  const status = useUpdates();
  const told = useRef<string | null>(null);
  const version = status?.release?.version ?? null;
  const phase = status?.phase;
  const error = status?.error ?? null;
  useEffect(() => {
    if (phase === "ready" && version && error) {
      // Installing did not work, and the update is still there to try again.
      announce({
        id: ID,
        icon: TriangleAlert,
        title: `Orither ${version} could not be installed`,
        detail: error,
        action: { label: "Try again", run: () => void updates.install() },
        tone: "problem",
      });
    } else if (phase === "ready" && version) {
      if (told.current === version) return;
      told.current = version;
      announce({
        id: ID,
        icon: ArrowUpCircle,
        title: `Orither ${version} is ready`,
        detail: "Restart to finish updating. It takes a few seconds.",
        action: { label: "Restart", run: () => void updates.install() },
      });
    } else if (phase === "installing") {
      announce({ id: ID, icon: RotateCcw, title: `Installing Orither ${version}`, detail: "Orither opens again in a moment." });
    } else {
      dismiss(ID);
    }
  }, [phase, version, error]);
  return null;
}

export const updatesFeature: Feature = { id: ID, title: "Updates", icon: ArrowUpCircle, Ambient };
