import { ClipboardList, Copy, ListX, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";

import type { Feature } from "../../core/feature";
import { announce } from "../../core/island";
import { call, useHere, useNotice } from "../../core/link";
import { listed } from "../../core/motion";
import { OffNotice, useOff } from "../../ui/Access";
import { linkEntries } from "../../ui/anywhere";
import { Button, CopyButton, Empty, Loaded, PageHead, Toggle, when } from "../../ui/kit";
import { menuOf, type Entry } from "../../ui/Menu";
import { Bone, Skeleton, times, uneven, Words } from "../../ui/Skeleton";
import { sendFiles } from "../files/send";
import "./clipboard.css";

/** Long enough to read why, and to send them instead. */
const TOO_LARGE_LASTS = 12_000;

interface Clip {
  id: number;
  text: string | null;
  files: string[];
  from: "phone" | "computer";
  time: number;
}

interface State {
  enabled: boolean;
  history: Clip[];
}

/** What was copied on either side. The computer keeps it, so it shows with the phone away too. */
export function useClipboard() {
  const state = useHere<State>("clipboard", "state");
  useNotice("clipboard", "changed", state.reload);
  const share = (on: boolean) => void call("clipboard", "enable", { on }).then(state.reload);
  return { state, share };
}

/** Takes one out of the list, or all of them. What is on the clipboards stays there. */
const forget = (id?: number) => void call("clipboard", "forget", { id });

const ADDRESS = /^https?:\/\/\S+$/;

function clipEntries({ id, text }: Clip): Entry[] {
  const address = text?.trim() ?? "";
  return [
    text !== null && { icon: Copy, label: "Copy", run: () => void call("clipboard", "copy", { text }) },
    ...(ADDRESS.test(address) ? linkEntries(address).slice(0, 1) : []),
    "line",
    { icon: X, label: "Remove from the list", run: () => forget(id) },
    { icon: ListX, label: "Clear the list", run: () => forget() },
  ];
}

const clipBones = (
  <Skeleton className="page-body clips" open="down">
    {times(6, (at) => (
      <div key={at} className="clip">
        <p>
          <Words wide={uneven(at, 40, 88)} />
        </p>
        <span className="clip-from">
          <Words wide="9rem" />
        </span>
        <Bone className="button" width="calc(2rem + 45px)" height="var(--control)" style={{ border: 0, borderRadius: "var(--r-control)" }} />
      </div>
    ))}
  </Skeleton>
);

function Page() {
  const { state, share } = useClipboard();
  const off = useOff("clipboard");
  return (
    <div className="page">
      <PageHead title="Clipboard">
        {state.data && (
          <>
            {state.data.history.length > 0 && (
              <Button kind="quiet" onClick={() => forget()}>
                Clear
              </Button>
            )}
            <span className="dim">Share with the phone</span>
            <Toggle on={state.data.enabled} label="Share the clipboard with the phone" onChange={share} />
          </>
        )}
      </PageHead>
      {off && <OffNotice access={off} />}
      <Loaded remote={state} skeleton={clipBones}>
        {({ enabled, history }) =>
          history.length === 0 ? (
            <Empty title={enabled ? "Nothing copied yet" : "The clipboard is not shared"}>
              <p>{enabled ? "Copy text or files on either device, and paste them on the other." : "Turn it on to copy on one device and paste on the other."}</p>
            </Empty>
          ) : (
            <ul className="page-body clips">
              <AnimatePresence initial={false} mode="popLayout">
                {history.map((clip, at) => (
                  <motion.li key={clip.id} {...listed(at)} className="clip" {...menuOf("Copied", () => clipEntries(clip))}>
                    <p dir="auto" className="selectable">{clip.text ?? clip.files.join(", ")}</p>
                    <span className="clip-from">
                      {clip.from === "phone" ? "From the phone" : "From this computer"}, <time className="num">{when(clip.time)}</time>
                    </span>
                    {clip.text !== null && <CopyButton text={clip.text} kind="quiet" />}
                  </motion.li>
                ))}
              </AnimatePresence>
            </ul>
          )
        }
      </Loaded>
    </div>
  );
}

/** Says that copied files stayed where they were, and how they get across. */
function Ambient() {
  useNotice<{ from: Clip["from"] }>("clipboard", "too-large", ({ from }) => {
    const here = from === "computer";
    announce({
      id: "too-large",
      icon: ClipboardList,
      title: here ? "Too large to paste on the phone" : "Too large to paste here",
      detail: `Files are copied across up to 256 MB. ${here ? "Send these instead." : "On the phone, share these and choose “Send to computer”."}`,
      action: here ? { label: "Send files", run: () => void sendFiles().catch(() => {}) } : undefined,
      lasts: TOO_LARGE_LASTS,
    });
  });
  return null;
}

export const clipboard: Feature = { id: "clipboard", title: "Clipboard", icon: ClipboardList, Page, Ambient, tab: true };
