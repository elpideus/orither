import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { DARK, derive, isLight, LIGHT, type Theme } from "./palette";

function apply(theme: Theme | null) {
  const root = document.documentElement;
  const used = theme ?? (matchMedia("(prefers-color-scheme: light)").matches ? LIGHT : DARK);
  // Colours change all at once, never each at its own transition's pace.
  root.dataset.switching = "";
  for (const [name, color] of Object.entries(derive(used))) root.style.setProperty(name, color);
  const scheme = isLight(used) ? "light" : "dark";
  root.dataset.scheme = scheme;
  root.style.colorScheme = scheme;
  requestAnimationFrame(() => requestAnimationFrame(() => delete root.dataset.switching));
}

/** Takes on the desktop's colours, on Linux its font too, and then every change of them. Ends once they are on. */
export function followDesktopTheme(): Promise<void> {
  // WebKitGTK goes on drawing `system-ui` in the font it first had. theme/linux.rs keeps `sans-serif` up to date.
  if ("webkit" in window) document.documentElement.style.setProperty("--font", "sans-serif");
  void listen<Theme | null>("theme", (event) => apply(event.payload));
  return invoke<Theme | null>("theme").then(apply, () => apply(null));
}
