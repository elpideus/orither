import { MotionConfig } from "motion/react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";

import { phonesKnown } from "./core/link";
import { followDesktopTheme } from "./core/theme";
import { spring } from "./core/motion";
import { App } from "./ui/App";
import { catchRightClicks, keepSelectAllInFields } from "./ui/anywhere";
import { Boundary } from "./ui/Boundary";
import { Button, Empty } from "./ui/kit";
import { leaveSplash } from "./ui/splash";
import "./ui/motion.css";
import "./ui/app.css";

if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  await import("./dev/phone");
}

// The splash is there from the start (`index.html`). What is behind it waits for its colours, and for the
// phones, so that its first picture is not an empty one.
await Promise.allSettled([followDesktopTheme(), phonesKnown()]);

catchRightClicks();
keepSelectAllInFields();

/** What lets a style count that a script adds (`index.html`). There is none without Tauri. */
const nonce = document.querySelector("style")?.nonce;

const root = createRoot(document.getElementById("root")!);
// At once, so that the app is there, or the word that it is not, before the splash goes.
flushSync(() =>
  root.render(
    <MotionConfig transition={spring.glide} reducedMotion="user" nonce={nonce}>
      <Boundary
        place="window"
        instead={() => (
          <Empty title="Orither's window stopped working">
            <Button onClick={() => location.reload()}>Try again</Button>
          </Empty>
        )}
      >
        <App />
      </Boundary>
    </MotionConfig>,
  ),
);
void leaveSplash();
