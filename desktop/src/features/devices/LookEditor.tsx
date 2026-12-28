import { pictureDir } from "@tauri-apps/api/path";
import { open as pickFile } from "@tauri-apps/plugin-dialog";
import { ImagePlus, RotateCcw } from "lucide-react";
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";

import { call, usePeers, type PeerStatus } from "../../core/link";
import { Button, Dialog } from "../../ui/kit";
import { moveFocus } from "../../ui/Menu";
import { BrandField } from "./BrandField";
import { squareOf, type View } from "./crop";
import { Cropper } from "./Cropper";
import { LookPicture } from "./DevicePicture";
import { stopEditing, useEdited } from "./editing";
import { COLOURS, DRAWN, drawnOf, kept, lookOf, modelOf, soldAs, type Chosen, type Colour, type Drawn } from "./look";
import { ModelField } from "./ModelField";

const DRAWN_NAMES: Record<Drawn, string> = {
  hole: "A camera in the screen",
  drop: "A camera drop at the top",
  notch: "A notch at the top",
  plain: "Nothing in the screen",
  bezels: "An older phone, with wide edges",
  flip: "A phone that folds shut",
  fold: "A phone that opens like a book",
  tablet: "A tablet",
};

const COLOUR_NAMES: Record<Colour, string> = { graphite: "Graphite", silver: "Silver", sand: "Sand", rose: "Rose", violet: "Violet", blue: "Blue", teal: "Teal", green: "Green" };

/** Some pictures, one of which is chosen. */
function Pictures<T extends string>({ label, value, options, onChange }: { label: string; value: T | null; options: { value: T; label: string; picture: ReactNode }[]; onChange: (value: T) => void }) {
  return (
    <div className="look-choices" role="radiogroup" aria-label={label} onKeyDown={(event) => moveFocus(event, { next: ["ArrowRight", "ArrowDown"], back: ["ArrowLeft", "ArrowUp"] })?.click()}>
      {options.map((option, index) => (
        <button key={option.value} type="button" role="radio" aria-checked={option.value === value} aria-label={option.label} title={option.label} tabIndex={option.value === value || (value === null && index === 0) ? 0 : -1} onClick={() => onChange(option.value)}>
          {option.picture}
        </button>
      ))}
    </div>
  );
}

interface Opened {
  path: string;
  src: string;
  width: number;
  height: number;
}

function Editor({ phone }: { phone: PeerStatus }) {
  const { looks } = phone;
  const { said } = looks;
  const ids = useId();
  const [draft, setDraft] = useState<Chosen>(() => ({ ...looks.chosen, name: looks.chosen.name ?? looks.name, brand: looks.chosen.brand ?? said?.brand, model: looks.chosen.model ?? modelOf(said) }));
  const [opened, setOpened] = useState<Opened | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const own = useRef<HTMLDivElement>(null);
  const cropped = useRef(false);
  // The keyboard goes on where it was before the picture was cropped.
  useEffect(() => {
    // Until then the button takes nothing.
    if (busy) return;
    if (cropped.current && !opened) own.current?.querySelector("button")?.focus();
    cropped.current = opened !== null;
  }, [opened, busy]);
  const change = (part: Chosen) => setDraft((now) => ({ ...now, ...part }));
  const chosen = kept(draft, looks);
  const drawn = draft.drawn ?? drawnOf(said);

  /** One thing at a time, and what goes wrong is said where the person looks. */
  const work = async (then: () => Promise<void>) => {
    setBusy(true);
    setProblem(undefined);
    try {
      await then();
    } catch (error) {
      setProblem(String(error));
    }
    setBusy(false);
  };
  const choose = () =>
    work(async () => {
      const path = await pickFile({ multiple: false, title: "Choose a picture", defaultPath: await pictureDir().catch(() => undefined), filters: [{ name: "Pictures", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }] });
      if (path) setOpened({ path, ...(await call<Omit<Opened, "path">>("devices", "look", { path })) });
    });
  const crop = (view: View) =>
    work(async () => {
      const { picture } = await call<{ picture: string }>("devices", "crop", { path: opened!.path, ...squareOf(view, opened!) });
      change({ picture });
      setOpened(null);
    });
  const save = (event: FormEvent) => {
    event.preventDefault();
    void work(async () => {
      await call("devices", "choose", { peer: phone.id, chosen });
      stopEditing();
    });
  };

  if (opened)
    return (
      <>
        <Cropper src={opened.src} size={opened} busy={busy} onUse={(view) => void crop(view)} onBack={() => setOpened(null)} />
        {problem && <p className="problem">{problem}</p>}
      </>
    );
  return (
    <form className="look-editor" onSubmit={save}>
      <div className="look-top">
        <div className="look-preview">
          <LookPicture look={lookOf({ said, chosen })} size={148} />
        </div>
        <div className="look-fields">
          <label htmlFor={`${ids}-name`}>Name</label>
          <input id={`${ids}-name`} className="field" maxLength={80} autoComplete="off" spellCheck={false} value={draft.name ?? ""} onChange={(event) => change({ name: event.target.value })} data-autofocus />
          <label htmlFor={`${ids}-brand`}>Brand</label>
          <BrandField id={`${ids}-brand`} value={draft.brand ?? ""} onChange={(brand) => change({ brand })} />
          <label htmlFor={`${ids}-model`}>Model</label>
          <ModelField id={`${ids}-model`} value={draft.model ?? ""} soldAs={soldAs(draft.model ?? "", said)} onChange={(model) => change({ model })} />
        </div>
      </div>
      {draft.picture ? (
        <div className="look-own" ref={own}>
          <Button onClick={() => void choose()} disabled={busy}>
            <ImagePlus size={15} />
            Choose another picture…
          </Button>
          <Button onClick={() => change({ picture: undefined })}>Use the drawing</Button>
        </div>
      ) : (
        <>
          <Pictures label="Form" value={drawn} options={DRAWN.map((value) => ({ value, label: DRAWN_NAMES[value], picture: <LookPicture look={lookOf({ said, chosen: { drawn: value } })} size={40} /> }))} onChange={(value) => change({ drawn: value })} />
          <Pictures
            label="Colour"
            value={draft.colour ?? "none"}
            options={[{ value: "none" as Colour | "none", label: "No colour of its own", picture: <span className="look-colour" /> }, ...COLOURS.map((value) => ({ value, label: COLOUR_NAMES[value], picture: <span className="look-colour" data-colour={value} /> }))]}
            onChange={(value) => change({ colour: value === "none" ? undefined : value })}
          />
          <div className="look-own" ref={own}>
            <Button onClick={() => void choose()} disabled={busy}>
              <ImagePlus size={15} />
              Choose a picture…
            </Button>
          </div>
        </>
      )}
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <p className="look-note">Only this computer shows it like this. On the phone nothing changes.</p>
      <div className="dialog-actions">
        <Button
          kind="quiet"
          className="look-back"
          disabled={Object.keys(chosen).length === 0}
          onClick={() => {
            setDraft({ name: looks.name, brand: said?.brand, model: modelOf(said) });
            document.getElementById(`${ids}-name`)?.focus();
          }}
        >
          <RotateCcw size={15} />
          Back to how it was
        </Button>
        <Button onClick={stopEditing}>Cancel</Button>
        <Button kind="primary" type="submit" disabled={busy}>
          Save
        </Button>
      </div>
    </form>
  );
}

/** Asks what a phone is to be called and to look like on this computer. */
export function LookEditor() {
  const id = useEdited();
  const phone = usePeers()?.find((one) => one.id === id);
  return (
    <Dialog open={phone !== undefined} onClose={stopEditing} title="Name and picture">
      {phone && <Editor key={phone.id} phone={phone} />}
    </Dialog>
  );
}
