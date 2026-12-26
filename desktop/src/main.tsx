import { emit } from "@tauri-apps/api/event";
import { MotionConfig } from "motion/react";
import { createRoot } from "react-dom/client";

import { phonesKnown } from "./core/link";
import { followDesktopTheme } from "./core/theme";
import { spring } from "./core/motion";
import { App } from "./ui/App";
import { catchRightClicks, keepSelectAllInFields } from "./ui/anywhere";
import { Boundary } from "./ui/Boundary";
import { Button, Empty } from "./ui/kit";
import "./ui/motion.css";
import "./ui/app.css";

if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  await import("./dev/phone");
}

// The page's background is there from the start (theme.rs). What lies on it waits for its colours, and
// for the phones, so that the first picture is not an empty one.
await Promise.all([followDesktopTheme(), phonesKnown()]);

catchRightClicks();
keepSelectAllInFields();

createRoot(document.getElementById("root")!).render(
  <MotionConfig transition={spring.glide} reducedMotion="user">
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
);

// Two frames on, the first is on the screen, and theme/linux.rs lets the page be seen.
requestAnimationFrame(() => requestAnimationFrame(() => void emit("drawn")));
