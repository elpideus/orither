import { motion } from "motion/react";
import { useRef, useState } from "react";

import { call } from "../../core/link";
import { spring } from "../../core/motion";
import { Button } from "../../ui/kit";
import { Menu, MenuItem } from "../../ui/Menu";
import { SETUP, type At, type Step, type Words } from "./cable";
import { PhoneDrawing } from "./Drawing";
import { your } from "./parts";

function Language({ id, words }: { id: string; words: Words }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLSpanElement>(null);
  if (words.others.length === 0) return null;
  return (
    <>
      <span ref={button}>
        <Button kind="quiet" onClick={() => setOpen(true)} aria-haspopup="menu" aria-expanded={open}>
          Phone in another language?
        </Button>
      </span>
      <Menu open={open} onClose={() => setOpen(false)} anchor={button} label="The phone's language">
        {words.others.map((other) => (
          <MenuItem
            key={other.id}
            onPick={() => {
              setOpen(false);
              void call(SETUP, "words", { id, language: other.id });
            }}
          >
            {other.name}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
}

/** The rows to tap one after another. A line breaks between two of them, and inside one only if it is wider than the step. */
const Path = ({ rows }: { rows: string[] }) => rows.map((row, index) => <span key={row}>{index < rows.length - 1 ? `${row} › ` : row}</span>);

/** What to do on the phone, all of it at once. A step grows when it is pressed, and then says where else to look. */
export function Steps({ steps, brand }: { steps: Step[]; brand: string }) {
  const [open, setOpen] = useState<string>();
  return (
    <ol className="steps" style={{ width: `min(100%, ${steps.length * 24}em)`, gridTemplateColumns: steps.map(({ id }) => `minmax(0, ${id === open ? 1.8 : 1}fr)`).join(" ") }}>
      {steps.map((step, index) => (
        <motion.li key={step.id} layout="position" transition={spring.glide}>
          <button type="button" aria-expanded={step.id === open} onClick={() => setOpen(step.id === open ? undefined : step.id)}>
            <PhoneDrawing screen={step.screen} search={step.search} brand={brand} cut />
            <span className="step-words">
              {steps.length > 1 && <span className="step-number num">{index + 1}</span>}
              {step.search ? <span className="step-path">Search Settings for “{step.search}”</span> : step.path.length > 0 && <span className="step-path"><Path rows={step.path} /></span>}
              <strong>{step.title}</strong>
              {step.detail && <span>{step.detail}</span>}
              {step.id === open && step.search && <span className="step-path step-more"><span>Or go there: </span><Path rows={step.path} /></span>}
              {step.id === open && step.help && <span className="dim step-more">{step.help}</span>}
            </span>
          </button>
        </motion.li>
      ))}
    </ol>
  );
}

const COUNTED = ["", "One thing", "Two things", "Three things"];

/** The way to the switch that lets the cable work. The computer sees when it is on, so nothing is pressed here. */
export function BeforeDebugging({ phone: { id, name, brand, steps, words } }: { phone: At<"steps"> }) {
  return (
    <div className="guide-steps">
      <header>
        <h2 role="status">{`${COUNTED[steps.length] ?? "A few things"} to do on ${your(name)}`}</h2>
        <p className="dim">Orither goes on by itself after the last one.</p>
      </header>
      <Steps steps={steps} brand={brand} />
      <Language id={id} words={words} />
    </div>
  );
}
