// What the pretend phones look like. The measures are those of real phones' screens.

import type { PeerStatus } from "../core/link";
import type { Chosen, Form, Looks, Said, Screen } from "../features/devices/look";
import { picture } from "./made";

const said = (maker: string, brand: string, model: string, code: string, screen: Screen | null, form: Form = "phone"): Said => ({ maker, brand, model, code, form, screen });

const phones: Record<string, Said | null> = {
  poco: said("Xiaomi", "POCO", "POCO F7", "25053PC47G", { width: 1280, height: 2772, mm: [72.7, 157.4], corner: 130, cut: { kind: "hole", x: 604, y: 52, width: 72, height: 72 } }),
  work: said("samsung", "Samsung", "Galaxy A55", "SM-A556B", { width: 1080, height: 2340, mm: [69.2, 150], corner: 96, cut: { kind: "hole", x: 505, y: 45, width: 70, height: 70 } }),
  old: said("Xiaomi", "Redmi", "Redmi Note 4", "Redmi Note 4", { width: 1080, height: 1920, mm: [68.5, 121.8], corner: 0, cut: null }),
  drop: said("motorola", "Motorola", "moto g7", "moto g(7)", { width: 1080, height: 2270, mm: [68, 143], corner: 80, cut: { kind: "drop", x: 455, y: 0, width: 170, height: 84 } }),
  fold: said("Google", "Google", "Pixel 9 Pro Fold", "Pixel 9 Pro Fold", { width: 2076, height: 2152, mm: [140, 145], corner: 90, cut: { kind: "hole", x: 1900, y: 60, width: 84, height: 84 } }, "fold"),
  flip: said("motorola", "Motorola", "razr 50 ultra", "XT2451-3", { width: 1080, height: 2640, mm: [66.6, 162.8], corner: 110, cut: { kind: "hole", x: 505, y: 40, width: 70, height: 70 } }, "flip"),
  tablet: said("samsung", "Samsung", "Galaxy Tab S9", "SM-X710", { width: 2560, height: 1600, mm: [237, 148], corner: 50, cut: null }, "tablet"),
  nameless: said("", "", "", "", { width: 720, height: 1600, mm: null, corner: 0, cut: { kind: "notch", x: 210, y: 0, width: 300, height: 60 } }),
  silent: null,
};

const names: Record<string, string> = { old: "Kitchen", drop: "moto g7", fold: "Pixel 9 Pro Fold", flip: "razr", tablet: "Galaxy Tab S9", nameless: "phone", silent: "Not heard from yet" };

export const looksOf = (id: string): Looks => ({ name: names[id] ?? phones[id]?.model ?? id, said: phones[id] ?? null, chosen: {} });

export const fleet: PeerStatus[] = Object.keys(names).map((id, index) => ({
  id,
  device: { name: names[id], kind: "phone" },
  paired_at: 1_760_000_000 - index,
  online: index % 3 !== 1,
  route: index % 3 === 1 ? null : "local",
  looks: looksOf(id),
}));

/** What the computer answers for `devices`. */
export function devices(method: string, body: { peer?: string; chosen?: Chosen }, peers: PeerStatus[]): { answer: unknown; peers?: PeerStatus[] } {
  if (method === "look") return { answer: { src: picture("a photo", 1200, 800), width: 1200, height: 800 } };
  if (method === "crop") return { answer: { picture: "0123456789abcdef0123456789abcdef" } };
  const changed = (peer: PeerStatus) => ({ ...peer, device: { ...peer.device, name: body.chosen?.name ?? peer.looks.name }, looks: { ...peer.looks, chosen: body.chosen ?? {} } });
  return { answer: null, peers: peers.map((peer) => (peer.id === body.peer ? changed(peer) : peer)) };
}
