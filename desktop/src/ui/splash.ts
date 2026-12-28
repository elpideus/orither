/** The splash of `index.html`, which says itself when it moves, and when it was seen as one gesture. */
export type Splash = HTMLElement & { moves: Promise<void>; arrived: Promise<void> };

/** How long that may keep the app, where the page is drawn too slowly for it. */
const AT_MOST = 1500;
/** The release in `index.html`, and a frame more. */
const LEAVES = 300;

const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

/**
 * Lets the splash go, once what it waited for is behind it, whether that is the app or what says that
 * the app failed. There is none on a page that was loaded again.
 */
export async function leaveSplash() {
  const splash = document.getElementById("splash") as Splash | null;
  if (!splash) return;
  // Orither started in the background: whoever opens the window later waits for nothing.
  if (!document.hidden) {
    await Promise.race([splash.arrived, wait(AT_MOST)]);
    splash.dataset.leaving = "";
    await wait(LEAVES);
  }
  splash.remove();
}
