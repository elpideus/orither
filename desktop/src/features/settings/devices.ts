/** What a device of the phone's is on this computer, where there is anything to say. */
type How =
  /** In every program's list. With `restart` a program sees it after it was started again, and not every program does. */
  | { kind: "device"; name: string; restart?: boolean }
  /** All this computer plays is played there too. */
  | { kind: "copy" }
  /** By way of a virtual cable, which `name` is the end of. */
  | { kind: "cable"; name: string }
  /** The same, and there is none yet: where to get one. */
  | { kind: "cable"; get: string };

export interface Device {
  id: "microphone" | "speaker" | "camera";
  on: boolean;
  /** Somebody stopped it at the phone, and it stays off until it is turned on here. */
  stopped?: boolean;
  /** It is stopped because another computer has it now. */
  taken?: boolean;
  /** Why it cannot be used on this computer, in the computer's own words. */
  blocked: string | null;
  /** Whether a one-time setup here would make it work. */
  setup?: boolean;
  how: How | null;
}

const PLAYS_BOTH = "Your phone plays everything this computer plays. This computer goes on too: turn its volume down to hear only the phone.";

/** Where programs find it, and when the phone lends it. */
export function wordsOn({ id, stopped, taken, blocked, how }: Device): string {
  if (blocked !== null) return blocked;
  if (taken) return "Another computer uses it now. Turn it on to take it back.";
  if (stopped) return "Stopped on your phone. Turn it on to use it again.";
  if (how?.kind === "copy") return PLAYS_BOTH;
  if (how?.kind === "cable") return "name" in how ? `In your program, choose “${how.name}” as the microphone. The phone listens only while one records.` : "";
  const name = how?.name ?? "";
  if (how?.restart) return `Browsers and OBS find it as “${name}” once they were started again. It films only while one uses it. Turn it off here: Windows' switch for cameras does not reach it.`;
  return {
    microphone: `Apps here find it as “${name}”. It listens only while one records.`,
    speaker: `Plays this computer's sound on the phone, as “${name}”.`,
    camera: `Apps here find it as “${name}”. It films only while one uses it.`,
  }[id];
}

/** Where to get what it still needs. */
export const getFor = ({ how }: Device) => (how?.kind === "cable" && "get" in how ? how.get : undefined);

/** Whether a click here leads to what it still needs. */
export const canBeReady = (device: Device) => device.setup === true || getFor(device) !== undefined;

/** What of the phone's sound and camera this computer is not ready for, whatever the phone allows. */
export const notReady = (devices: Device[] = []) => devices.filter(({ blocked }) => blocked !== null);

/** The clipboard and what this computer can take of the phone's sound and camera as it is now, in a few words. */
export function readyHere(devices: Device[]): string {
  const ready = ["Clipboard", ...devices.filter(({ blocked }) => blocked === null).map(({ id }) => id)];
  return ready.length === 1 ? ready[0] : `${ready.slice(0, -1).join(", ")} and ${ready.at(-1)}`;
}
