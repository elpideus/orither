import { TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useReducer } from "react";

import { counted, worth, type Uses } from "../../core/frecency";
import { announce } from "../../core/island";
import { call, focusedId, media, useCall, usePhone, type Remote } from "../../core/link";
import { remember, setting, useSetting } from "../../core/settings";
import { use, useUses } from "../../core/usage";
import { PhonePicture } from "../../ui/PhonePicture";

export interface App {
  package: string;
  label: string;
}

/** The phone's apps, remembered between runs so that they can be searched before it connects. */
export function useApps(): Remote<App[]> {
  const phone = usePhone();
  const listed = useCall<App[]>("apps", "list");
  const [kept] = useSetting<App[] | null>(`apps.list.${phone?.id}`, null);
  useEffect(() => {
    if (phone && listed.data && JSON.stringify(listed.data) !== JSON.stringify(kept)) remember(`apps.list.${phone.id}`, listed.data);
  }, [phone, listed.data, kept]);
  return { ...listed, data: listed.data ?? kept ?? undefined };
}

/** Whether apps open in windows here, which is what Orither is used for most, or on the phone. */
export function useIntegrated() {
  return useSetting("apps.integrated", true);
}

/** Before 0.7 only the order of the apps opened last was kept: it counts as one use each, the last ones worth more. */
function carryOver(phone: string) {
  const recent = setting<string[]>(`apps.recent.${phone}`, []);
  if (recent.length === 0 || setting<Uses | null>(`used.apps.${phone}`, null)) return;
  const now = Date.now();
  remember(`used.apps.${phone}`, recent.reduceRight<Uses>((uses, name, at) => counted(uses, name, now - at * 3_600_000), {}));
}

/** How much each app was used from here on the phone in focus. */
export function useAppUses(): Uses {
  const phone = usePhone()?.id ?? "none";
  useMemo(() => carryOver(phone), [phone]);
  return useUses(`apps.${phone}`);
}

/**
 * The apps used most and last first, then the rest in the phone's order. They keep their places while
 * the person sees them: a click counts as a use, and the next one would meet another app.
 */
export function useMostUsed(apps: App[] | undefined): App[] {
  const phone = usePhone()?.id;
  const now = useAppUses();
  const [unseen, wentUnseen] = useReducer((times: number) => times + 1, 0);
  useEffect(() => {
    const changed = () => document.hidden && wentUnseen();
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const uses = useMemo(() => now, [phone, unseen]);
  return useMemo(() => {
    const now = Date.now();
    return [...(apps ?? [])].sort((a, b) => worth(uses[b.package], now) - worth(uses[a.package], now));
  }, [apps, uses]);
}

/** How long a reason an app did not open stays on screen. */
const PROBLEM_LASTS = 12_000;

/** Opens an app on the phone, or in a window of its own here, and says so when it cannot. */
export function launch(app: App, integrated: boolean, phone = focusedId()) {
  use(`apps.${phone ?? "none"}`, app.package);
  const opening = integrated ? call("screen", "app", { ...app }, phone) : call("apps", "open", { package: app.package }, phone);
  return opening.catch((error: unknown) =>
    announce({ id: `open-${app.package}`, icon: TriangleAlert, title: `${app.label} did not open`, detail: String(error), tone: "problem", lasts: PROBLEM_LASTS }),
  );
}

export function Icon({ app, size }: { app: App; size: number }) {
  return <PhonePicture className="app-icon" src={media.url("apps", "icon", { package: app.package })} size={size} />;
}
