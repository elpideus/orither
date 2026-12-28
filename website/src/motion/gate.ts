// The loading screen and its button. The ring shows what has really arrived; the button lets the sound play.

import { gsap, hold } from "./clock";
import { load, play, setSound } from "./sound";

type Tell = (sound: boolean) => void;
const root = document.documentElement;
const waiting = new Set<Promise<unknown>>();
let begun: Tell[] | null = [];

/** Something the memory needs before it can play. */
export const needs = <T>(work: Promise<T>) => (waiting.add(work), work);
/** Runs when the visitor has come in, or at once where there is no gate. */
export function whenPlayed(tell: Tell) {
  if (begun && root.hasAttribute("data-gated")) begun.push(tell);
  else tell(false);
}

export function openGate() {
  const gate = document.querySelector<HTMLElement>("[data-gate]");
  if (!gate) return;
  if (!root.hasAttribute("data-gated")) return void gate.remove();
  const find = <E extends Element>(name: string) => gate.querySelector<E>(`[data-${name}]`)!;
  const [button, ring, orbit, count] = [find<HTMLButtonElement>("play"), find<SVGElement>("ring"), find<SVGElement>("orbit"), find("count")];
  const behind = [...document.body.children].filter((one): one is HTMLElement => one instanceof HTMLElement && one !== gate && one.tagName !== "SCRIPT");
  for (const one of behind) one.inert = true;
  hold(true);

  // Somebody who reads another of the site's languages is told so, and never sent there.
  const other = find<HTMLAnchorElement>("other");
  const others = JSON.parse(other.dataset.others!) as Record<string, { href: string; text: string; lang: string }>;
  const mine = root.lang.toLowerCase();
  const theirs = navigator.languages.map((one) => one.toLowerCase());
  const known = Object.keys(others);
  const latin = (one: string) => (/^es-(?!es)/.test(one) ? "es-419" : one === "pt" ? "pt-br" : one);
  const best = theirs.map((one) => known.find((id) => id === latin(one)) ?? known.find((id) => id === one.split("-")[0])).find(Boolean);
  if (best && best !== mine && !(mine === "en" && best === "en")) Object.assign(other, { ...others[best], hidden: false, textContent: others[best].text });

  needs(document.fonts.ready);
  needs(load());
  gate.focus({ preventScroll: true });
  const shown = { part: 0 };
  let arrived = 0;
  const draw = () => {
    ring.style.strokeDasharray = shown.part < 1 ? `${shown.part} 1` : "none";
    orbit.setAttribute("transform", `rotate(${shown.part * 360} 100 100)`);
    count.textContent = String(Math.round(shown.part * 100));
  };
  const go = (part: number, duration = 0.5) => gsap.to(shown, { part, duration, ease: "power2.out", overwrite: true, onUpdate: draw });

  const ready = () => go(1, 0.45).then(() => {
    gate.toggleAttribute("data-ready", true);
    button.disabled = false;
    find("status").textContent = button.getAttribute("aria-label");
    // At rest the dot goes round slowly, as the mark's does.
    gsap.to(orbit, { rotation: 360, svgOrigin: "100 100", duration: 14, ease: "none", repeat: -1 });
  });
  // What has not come within a few seconds can still come later: nobody waits for it here.
  go(0.08, 0.4);
  // By now every part of the page has said what it needs.
  addEventListener("DOMContentLoaded", () => {
    const all = [...waiting];
    for (const one of all) void one.catch(() => undefined).then(() => go(0.08 + (0.9 * ++arrived) / all.length));
    void Promise.race([Promise.allSettled(all), new Promise((late) => setTimeout(late, 6000))]).then(ready);
  });

  let left = false;
  const leave = async (sound: boolean) => {
    if (left) return;
    left = true;
    if (sound) await setSound(true).then(() => play("play")).catch(() => undefined);
    try { sessionStorage.setItem("played", "1"); } catch { /* Then the gate shows again next time. */ }
    for (const one of behind) one.inert = false;
    root.removeAttribute("data-gated");
    gate.style.display = "grid";
    gate.style.pointerEvents = "none";
    // The ring goes out over the desk, and the dark goes with it.
    gsap.timeline({ onComplete: () => gate.remove() })
      .to(gate.querySelectorAll("[data-when], [data-rest], [data-label]"), { autoAlpha: 0, duration: 0.35, ease: "leave" }, 0)
      .to(orbit, { autoAlpha: 0, duration: 0.2 }, 0.1)
      .to(button.querySelector("svg"), { scale: 9, autoAlpha: 0, duration: 1.5, ease: "power2.in" }, 0.25)
      .to(gate, { backgroundColor: "rgba(6,6,6,0)", duration: 1.1, ease: "power1.inOut" }, 0.45);
    gsap.delayedCall(0.9, () => {
      hold(false);
      const tell = begun ?? [];
      begun = null;
      for (const one of tell) one(sound);
    });
  };
  button.addEventListener("click", () => void leave(true));
  find("silent").addEventListener("click", () => void leave(false));
  gate.addEventListener("keydown", ({ key, target }) => {
    if (!gate.hasAttribute("data-ready")) return;
    if (key === "Escape") void leave(false);
    else if (target === gate && (key === "Enter" || key === " ")) void leave(true);
  });
}
