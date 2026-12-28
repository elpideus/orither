import type { Splash } from "./ui/splash";

/** How long the mark may keep the app from starting, where the page is drawn too slowly for it, or not at all. */
const AT_MOST = 500;

// All of the app runs before anything of it shows, and nothing new is drawn meanwhile. So that comes once the mark
// moves (`index.html`): what already moves goes on by itself. A page that nobody sees has nothing to wait for.
const splash = document.getElementById("splash") as Splash | null;
if (splash && !document.hidden) await Promise.race([splash.moves, new Promise((done) => setTimeout(done, AT_MOST))]);

await import("./main");
