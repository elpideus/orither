import { MessageCircle, RotateCw, TriangleAlert } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState, type FormEvent } from "react";

import { call } from "../../core/link";
import { ease } from "../../core/motion";
import { Button, Empty } from "../../ui/kit";
import { QrCode } from "../../ui/Pair";
import { NOT_AFFILIATED, choose, type Client } from "./client";

const BY_QR = ["Open WhatsApp on your phone.", "Tap ⋮ (or Settings on an iPhone), then Linked devices.", "Tap Link a device, and point the phone at this code."];
const BY_CODE = [
  "Open WhatsApp on your phone.",
  "Tap ⋮ (or Settings on an iPhone), then Linked devices.",
  "Tap Link a device, then Link with phone number instead, and type this code.",
];

function Steps({ steps }: { steps: string[] }) {
  return (
    <ol className="wa-steps">
      {steps.map((step, index) => (
        <li key={step}>
          <span className="num">{index + 1}</span>
          {step}
        </li>
      ))}
    </ol>
  );
}

function NumberForm({ onBack }: { onBack: () => void }) {
  const [number, setNumber] = useState("");
  const [problem, setProblem] = useState<string>();
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setProblem(undefined);
    call("whatsapp", "link", { phone: number }).catch((error: string) => setProblem(String(error)));
  };
  return (
    <form className="wa-number" onSubmit={submit}>
      <label htmlFor="wa-number">Your phone number, with its country code</label>
      <input id="wa-number" className="field" type="tel" inputMode="tel" placeholder="+39 333 123 4567" value={number} autoFocus onChange={(event) => setNumber(event.target.value)} />
      {problem && <p className="wa-problem">{problem}</p>}
      <div className="wa-number-actions">
        <Button type="button" kind="quiet" onClick={onBack}>
          Use the QR code
        </Button>
        <Button type="submit" kind="primary" disabled={number.replace(/\D/g, "").length < 7}>
          Get a code
        </Button>
      </div>
    </form>
  );
}

/** Linking Orither's own client to WhatsApp on the phone, by a QR code or a code typed there. */
export function LinkPage({ client }: { client: Client }) {
  const [byNumber, setByNumber] = useState(false);

  if (client.missing) {
    return (
      <section className="pane whatsapp-page">
        <Empty icon={MessageCircle} title="This copy of Orither has no WhatsApp client">
          <p>Its helper program is missing. WhatsApp Web still works.</p>
          <Button onClick={() => void choose("web")}>Use WhatsApp Web</Button>
        </Empty>
      </section>
    );
  }

  const step = client.state === "linking" ? client.step : null;
  const code = step?.kind === "pair_code" ? step.code : null;
  const waiting = !step && (client.state === "linking" || client.state === "connecting");
  const stopped = !step && !waiting;
  const backToQr = () => {
    setByNumber(false);
    void call("whatsapp", "link", {});
  };

  return (
    <section className="pane wa-link">
      <div className="wa-link-body">
        <div className="wa-link-words">
          <h1>Link WhatsApp to Orither</h1>
          <Steps steps={code || byNumber ? BY_CODE : BY_QR} />
          {!stopped && !byNumber && !code && (
            <Button kind="quiet" onClick={() => setByNumber(true)}>
              Link with phone number instead
            </Button>
          )}
          {code && (
            <Button kind="quiet" onClick={backToQr}>
              Use the QR code instead
            </Button>
          )}
          <p className="wa-link-note dim">
            Orither shows as a linked device on your phone, and you can remove it there at any time. Your account could be banned for using it. {NOT_AFFILIATED}
          </p>
          <Button kind="quiet" className="wa-link-web" onClick={() => void choose("web")}>
            Use WhatsApp Web instead
          </Button>
        </div>

        <div className="pair-card wa-link-card">
          <AnimatePresence mode="popLayout" initial={false}>
            <motion.div
              key={stopped ? "stopped" : byNumber && !code ? "number" : (step?.code ?? "waiting")}
              className="pair-invite"
              initial={{ opacity: 0, scale: 0.97 }}
              animate={{ opacity: 1, scale: 1, transition: { duration: 0.3, ease: ease.out } }}
              exit={{ opacity: 0, transition: { duration: 0.2 } }}
            >
              {stopped ? (
                <div className="wa-link-stopped">
                  {client.error && <TriangleAlert size={26} strokeWidth={1.5} />}
                  <p>{client.error ?? "Not linked."}</p>
                  <Button kind="primary" onClick={() => void call("whatsapp", "link", {}).catch(() => {})}>
                    <RotateCw size={15} />
                    {client.error ? "Try again" : "Link"}
                  </Button>
                </div>
              ) : code ? (
                <p className="pair-code wa-code selectable num" aria-label={`Code ${code}`}>
                  {code.split("-").map((part) => (
                    <span key={part}>{part}</span>
                  ))}
                </p>
              ) : byNumber ? (
                <NumberForm onBack={() => setByNumber(false)} />
              ) : step?.kind === "qr" ? (
                <QrCode text={step.code} label="WhatsApp's code to scan" />
              ) : (
                <div className="wa-link-waiting">
                  <span className="waiting" aria-label="Waiting" />
                  <p className="dim">Asking WhatsApp for a code</p>
                </div>
              )}
            </motion.div>
          </AnimatePresence>
          {step?.kind === "qr" && !byNumber && <p className="dim">The code changes every few seconds.</p>}
          {code && <p className="dim">Type it on your phone within a few minutes.</p>}
        </div>
      </div>
    </section>
  );
}
