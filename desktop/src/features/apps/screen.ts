import { TriangleAlert } from "lucide-react";

import { announce } from "../../core/island";
import { call, focusedId } from "../../core/link";
import { setting, useSetting } from "../../core/settings";

/** Whether the phone stays dark while its screen shows here. */
export const useScreenOff = () => useSetting("screen.off", true);

/** Shows the phone's own screen in a window here. */
export function viewScreen(phone = focusedId()) {
  return call("screen", "view", { screenOff: setting("screen.off", true) }, phone).catch((error: unknown) =>
    announce({ id: "view-screen", icon: TriangleAlert, title: "The phone's screen did not open", detail: String(error), tone: "problem", lasts: 12_000 }),
  );
}
