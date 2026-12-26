import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as pickFile } from "@tauri-apps/plugin-dialog";
import { TriangleAlert } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { announce } from "../../../core/island";
import { call, media } from "../../../core/link";
import { doneWith, madeReady, measuredVideo, playableToSend, type Attached, type Measured } from "./files";

/** A file about to be sent. */
export interface Going {
  /** The file as it was chosen. */
  file: Attached;
  /** A picture as WhatsApp's apps would send it, smaller and upright. */
  ready?: Attached;
  measured: Measured;
  /** The address to show it from. */
  preview?: string;
  caption: string;
  /** As a file, untouched, rather than as a picture or a video. */
  asFile: boolean;
}

/** What the computer is told of a file to send. */
export function toSend({ file, ready, measured, caption, asFile }: Going) {
  if (asFile) return { token: file.token, as: "document", caption };
  return { token: (ready ?? file).token, caption, ...measured };
}

async function prepared(file: Attached): Promise<Going> {
  const going: Going = { file, measured: {}, caption: "", asFile: false };
  if (file.kind === "video") return { ...going, preview: await playableToSend(file.token).catch(() => undefined) };
  if (file.kind !== "image") return going;
  const answer = await fetch(media.url("whatsapp", "attached", { token: file.token }));
  going.preview = URL.createObjectURL(await answer.blob());
  try {
    const { file: ready, measured } = await madeReady(going.preview, file.name);
    return { ...going, ready, measured };
  } catch {
    // A picture this computer cannot read goes as the file it is.
    return { ...going, asFile: true };
  }
}

function letGo({ file, ready, preview }: Going) {
  if (preview) doneWith(preview);
  for (const kept of [file, ready]) if (kept) void call("whatsapp", "detach", { token: kept.token }).catch(() => {});
}

const asBase64 = (file: Blob) =>
  new Promise<string>((done, failed) => {
    const reader = new FileReader();
    reader.onload = () => done(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => failed(reader.error);
    reader.readAsDataURL(file);
  });

const notAdded = (error: unknown) => announce({ id: "whatsapp-attach", icon: TriangleAlert, title: "Not added", detail: String(error), tone: "problem", lasts: 8_000 });

/** The files about to be sent in a chat: chosen, pasted or dropped. */
export function useGoing() {
  const [files, setFiles] = useState<Going[]>([]);
  const [busy, setBusy] = useState(false);
  const latest = useRef(files);
  latest.current = files;
  useEffect(() => () => latest.current.forEach(letGo), []);

  const add = useCallback(async (asked: Promise<{ files: Attached[] }>) => {
    setBusy(true);
    try {
      for (const file of (await asked).files) {
        const going = await prepared(file);
        setFiles((files) => [...files, going]);
        if (file.kind !== "video" || !going.preview) continue;
        // It can be sent before its size and first picture are known, or without them.
        void measuredVideo(going.preview).then((measured) => setFiles((files) => files.map((one) => (one.file.token === file.token ? { ...one, measured } : one))));
      }
    } catch (error) {
      notAdded(error);
    } finally {
      setBusy(false);
    }
  }, []);

  return {
    files,
    busy,
    choose: useCallback(async () => {
      const picked = await pickFile({ multiple: true, directory: false, title: "Send files" }).catch(() => null);
      const paths = typeof picked === "string" ? [picked] : (picked ?? []);
      if (paths.length) await add(call("whatsapp", "attach", { paths }));
    }, [add]),
    drop: useCallback((paths: string[]) => void add(call("whatsapp", "attach", { paths })), [add]),
    paste: useCallback(
      async (pasted: File[]) => {
        for (const file of pasted) await add(asBase64(file).then((data) => call("whatsapp", "attach", { data, name: file.name || "Pasted picture.png" })));
      },
      [add],
    ),
    change: useCallback((at: number, how: Partial<Going>) => setFiles((files) => files.map((file, index) => (index === at ? { ...file, ...how } : file))), []),
    remove: useCallback((at: number) => {
      const file = latest.current[at];
      if (file) letGo(file);
      setFiles((files) => files.filter((_, index) => index !== at));
    }, []),
    /** They are sent, or not wanted. */
    clear: useCallback(() => {
      latest.current.forEach(letGo);
      setFiles([]);
    }, []),
  };
}

/** Files dragged over the window from elsewhere: whether they are over it now, and where they go when let go. */
export function useDropped(then: (paths: string[]) => void): boolean {
  const [over, setOver] = useState(false);
  const latest = useRef(then);
  latest.current = then;
  useEffect(() => {
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "enter") setOver(payload.paths.length > 0);
      if (payload.type === "leave") setOver(false);
      if (payload.type === "drop") {
        setOver(false);
        if (payload.paths.length) latest.current(payload.paths);
      }
    });
    return () => void listening.then((stop) => stop());
  }, []);
  return over;
}
