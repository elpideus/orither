import { call } from "../../core/link";
import { Button, Segmented } from "../../ui/kit";
import type { useCallSound } from "./state";

type Sound = NonNullable<ReturnType<typeof useCallSound>>;

/** Where the call going on is heard. Only for a computer that can carry it: ask `sound.can` first. */
export function SoundSwitch({ sound }: { sound: Sound }) {
  return <Places label="Call sound" value={sound.where === "another" ? null : sound.where} onChange={sound.move} />;
}

/** Where the person talks in the calls they answer or dial here. Ask `sound.can` first too. */
export function TalkSwitch({ sound }: { sound: Sound }) {
  return <Places label="Talk on" value={sound.prefers} onChange={sound.prefer} />;
}

function Places({ label, value, onChange }: { label: string; value: "computer" | "phone" | null; onChange: (to: "computer" | "phone") => void }) {
  return (
    <Segmented
      label={label}
      value={value}
      options={[
        { value: "computer", label: "Computer" },
        { value: "phone", label: "Phone" },
      ]}
      onChange={onChange}
    />
  );
}

/** Beside `sound.detail` where `sound.why` is "microphone": Windows keeps it from programs until the person allows it there. */
export function MicrophoneSettings() {
  return <Button onClick={() => void call("calls", "microphone-settings").catch(() => {})}>Open microphone settings</Button>;
}
