// What a phone allows, and the lists that try a layout: long names, other scripts, very many.

import type { Access, Allowed } from "../core/access";
import { DARK, LIGHT, type Theme } from "../core/palette";
import schemes from "./schemes.json";

const all = ["notifications", "messages", "calls", "contacts", "whatsapp", "apps", "app-windows", "screen", "touch", "typing", "clipboard", "microphone", "speaker", "camera", "photos", "files", "handoff", "background", "restarts"];

const item = (id: string, more: Partial<Access> = {}): Access => ({ id, state: "ready", missing: [], limits: [], ...more });

/** ?off: much is off. ?turnedoff: the person switched two off. ?basic: the downloaded app. ?helperless=developer|network|wifi|starting|cable: its helper does not run, and why. */
export function access(params: URLSearchParams): Allowed {
  const off: Partial<Record<string, Partial<Access>>> = params.has("basic")
    ? Object.fromEntries(["notifications", "messages", "calls", "touch", "typing", "app-windows", "restarts"].map((id) => [id, { state: "off", missing: ["full-app"] }]))
    : params.has("off")
      ? {
          notifications: { state: "off", missing: ["notification-access"] },
          messages: { state: "off", missing: ["notification-access"] },
          photos: { state: "off", missing: ["permission:READ_MEDIA_IMAGES"] },
          files: { state: "off", missing: ["all-files"] },
          calls: { state: "off", missing: ["permission:CALL_PHONE", "permission:READ_CALL_LOG"] },
          contacts: { state: "off", missing: ["permission:READ_CONTACTS"] },
          touch: { state: "off", missing: ["accessibility"] },
          typing: { state: "off", missing: ["accessibility"] },
          microphone: { state: "off", missing: ["accessibility"] },
          camera: { state: "off", missing: ["accessibility"] },
          "app-windows": { state: "off", missing: ["extended"] },
          background: { state: "off", missing: ["battery", "autostart"] },
        }
      : params.has("turnedoff")
        ? { notifications: { state: "off", missing: ["turned-off"] }, camera: { state: "off", missing: ["turned-off"] }, photos: { state: "off", missing: ["turned-off"] } }
        : params.has("helperless")
          ? {
              screen: { limits: ["passwords-hidden"] },
              messages: { limits: ["new-only", "codes-hidden"] },
              clipboard: { limits: ["by-tap"] },
              "app-windows": { state: "off", missing: ["extended"] },
              handoff: { state: "off", missing: ["extended"] },
              restarts: { developer: { state: "off", missing: ["developer-options"] }, network: { state: "off", missing: ["network"] }, wifi: { state: "off", missing: ["wifi"] }, cable: { state: "off", missing: ["extended"] } }[params.get("helperless") ?? ""] as Partial<Access> | undefined,
            }
          : { screen: { state: "asks" }, restarts: { state: "never" }, background: { unsure: true } };
  return { items: all.map((id) => item(id, turnedOn.has(id) ? {} : off[id])), engine: !params.has("basic") && !params.has("helperless") };
}

const turnedOn = new Set<string>();

/** What the person does on the phone after it was asked: turns on the switch for `id`, and so all it covers. */
export function turnOn(id: string, params: URLSearchParams) {
  const { items } = access(params);
  const missing = items.find((item) => item.id === id)?.missing.join();
  for (const item of items) if (item.id === id || (!missing?.startsWith("permission:") && item.missing.join() === missing)) turnedOn.add(item.id);
}

/** ?dark and ?light: Orither's own colours. ?scheme=breeze-dark: a desktop's, as theme.rs reads it. ?pink: the owner's. */
export function themeOf(params: URLSearchParams): Theme | null {
  const name = params.has("pink") ? "grey-pink" : params.get("scheme");
  if (name) return (schemes as Record<string, Theme>)[name] ?? null;
  return params.has("light") ? LIGHT : params.has("dark") ? DARK : null;
}

const NAMES = [
  "Città di Lecce", "Übersetzer", "微信", "支付宝", "Госуслуги", "ヤフーカーナビ", "تطبيق الخرائط", "Google Maps", "Google Mail", "Microsoft Authenticator",
  "The extremely long name some shops give their loyalty card application", "Z", "7-Eleven", "Élysée", "Ōtsuka", "WhatsApp Business", "Poste Italiane", "카카오톡", "Vinted: compra e vendi vestiti e accessori di seconda mano",
];

/** Four hundred apps, some with names a grid does not like. */
export const manyApps = Array.from({ length: 400 }, (_, index) => ({
  package: `com.example.many${index}`,
  label: index < NAMES.length ? NAMES[index] : `${["Atlas", "Bosco", "Cedro", "Delta", "Eco", "Faro", "Grano", "Isola"][index % 8]} ${index}`,
}));

export const manyFiles = Array.from({ length: 2000 }, (_, index) => {
  const folder = index < 24;
  const name = folder ? `Folder ${index + 1}` : index === 24 ? "A file whose name goes on and on because somebody kept every version of the contract in it, final, final 2, signed.pdf" : `Document ${index}.${["pdf", "jpg", "mp4", "txt"][index % 4]}`;
  return { name, path: `/storage/emulated/0/${name}`, folder, size: folder ? 0 : (index * 7919) % 90_000_000, modified: Date.now() - index * 3_600_000, mime: folder ? null : ["application/pdf", "image/jpeg", "video/mp4", "text/plain"][index % 4] };
});
