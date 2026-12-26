import { BellRing, MessageCircle, Phone, TriangleAlert } from "lucide-react";
import { useState } from "react";

import { announce } from "../../core/island";
import { Back } from "../../ui/Back";
import { Button, Empty } from "../../ui/kit";
import { NOT_AFFILIATED, RISK, choose, type Client } from "./client";
import "./link.css";

const toWeb = () => void choose("web");

/** The WhatsApp page until Orither's own client is linked for the first time: what it is, what can happen, and the way out. */
export function Welcome({ client }: { client: Client }) {
  const [understood, setUnderstood] = useState(false);

  if (client.missing) {
    return (
      <section className="pane whatsapp-page">
        <Back />
        <Empty icon={MessageCircle} title="This copy of Orither has no WhatsApp client">
          <p>A part of it is missing. WhatsApp Web still works.</p>
          <Button onClick={toWeb}>Use WhatsApp Web</Button>
        </Empty>
      </section>
    );
  }
  const link = () =>
    choose("native", true).catch((error: unknown) => announce({ id: "whatsapp-choose", icon: TriangleAlert, title: "Not linked", detail: String(error), tone: "problem", lasts: 8_000 }));

  return (
    <section className="pane wa-link">
      <Back />
      <div className="wa-welcome">
        <h1>WhatsApp in Orither</h1>
        <p className="wa-welcome-lead">Orither shows your chats itself, in your desktop's colours, with no browser behind them. It links to WhatsApp on your phone as a device of its own.</p>
        <ul className="wa-welcome-has">
          <li>
            <MessageCircle size={18} />
            Messages, pictures, voice messages, reactions and polls
          </li>
          <li>
            <BellRing size={18} />
            New messages show on this computer
          </li>
          <li>
            <Phone size={18} />
            Calls and status stay on your phone
          </li>
        </ul>
        <div className="wa-risk">
          <TriangleAlert size={18} />
          <div>
            <strong>Your WhatsApp account could be banned</strong>
            <p>{RISK}</p>
            <label className="wa-tick">
              <input type="checkbox" checked={understood} onChange={(event) => setUnderstood(event.target.checked)} />I understand that WhatsApp could ban my account for this
            </label>
          </div>
        </div>
        <div className="wa-welcome-ways">
          <Button kind="primary" disabled={!understood} onClick={() => void link()}>
            Link with your phone
          </Button>
          <Button onClick={toWeb}>Worried? Use WhatsApp Web instead</Button>
        </div>
        <p className="wa-link-note dim">{NOT_AFFILIATED}</p>
      </div>
    </section>
  );
}
