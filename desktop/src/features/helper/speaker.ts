import type { Activity } from "../../core/island";

interface Island {
  announce: (activity: Activity) => void;
  dismiss: (id: string) => void;
}

/**
 * Says what the helper does, under one id. While a setup is on the screen it says nothing: the setup
 * starts the helper itself, waits for the phone where it has to, and tells at its end what is missing.
 */
export function speaker(id: string, { announce, dismiss }: Island) {
  let atSetup = false;
  return {
    say(activity: Omit<Activity, "id">) {
      if (!atSetup) announce({ ...activity, id });
    },
    over: () => dismiss(id),
    setupIsShown(shown: boolean) {
      if (shown && !atSetup) dismiss(id);
      atSetup = shown;
    },
  };
}
