import { open as pickFiles } from "@tauri-apps/plugin-dialog";

import { announce } from "../../core/island";
import { call, focusedId } from "../../core/link";
import { Check } from "lucide-react";

export interface Root {
  name: string;
  path: string;
  free: number;
  total: number;
}

/** Asks which files to send, and puts them in the phone's Download folder, or in `folder`. */
export async function sendFiles(folder?: string) {
  const phone = focusedId();
  const picked = await pickFiles({ multiple: true });
  const files = picked === null ? [] : [picked].flat();
  if (files.length === 0) return false;
  const [root] = folder ? [] : await call<Root[]>("files", "roots", {}, phone);
  const to = folder ?? `${root.path}/Download`;
  const sent = await call<string[]>("transfer", "upload", { files, folder: to }, phone);
  if (!folder) announce({ id: "sent", icon: Check, title: sent.length === 1 ? "File sent" : `${sent.length} files sent`, detail: `${sent.length === 1 ? `${sent[0]} is` : "They are"} in Download on the phone.`, lasts: 6_000 });
  return true;
}
