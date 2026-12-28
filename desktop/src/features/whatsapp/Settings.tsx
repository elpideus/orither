import { Bell, CheckCheck, Globe, MessageCircle, TriangleAlert } from "lucide-react";
import { useState } from "react";

import { announce } from "../../core/island";
import { call } from "../../core/link";
import { useNav } from "../../core/nav";
import { Button, Toggle } from "../../ui/kit";
import { OptionBones } from "../../ui/Skeleton";
import { choose, useClient, type Client } from "./client";
import "./settings.css";

function Choice({ value, picked, title, children, onPick, disabled }: { value: Client["mode"]; picked: boolean; title: string; children: string; onPick: () => void; disabled?: boolean }) {
  const Icon = value === "web" ? Globe : MessageCircle;
  return (
    <button className="option wa-option" role="radio" aria-checked={picked} disabled={disabled} onClick={onPick}>
      <Icon size={18} />
      <strong>{title}</strong>
      <p>{children}</p>
      <span className="wa-radio" aria-hidden />
    </button>
  );
}

/** The switch between being linked to and not, with a second press to unlink. */
function Unlink({ label = "Unlink" }: { label?: string }) {
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const unlink = async () => {
    setBusy(true);
    try {
      const { confirmed } = await call<{ confirmed: boolean }>("whatsapp", "unlink");
      announce({
        id: "whatsapp-unlinked",
        icon: MessageCircle,
        title: "Orither is unlinked",
        detail: confirmed ? "It is gone from your phone's linked devices." : "If it still shows under Linked devices on your phone, remove it there.",
        lasts: 8_000,
      });
    } finally {
      setBusy(false);
      setArmed(false);
    }
  };
  return armed ? (
    <Button kind="danger" disabled={busy} onClick={() => void unlink()} onBlur={() => !busy && setArmed(false)} autoFocus>
      {busy ? "Unlinking…" : "Unlink from your phone"}
    </Button>
  ) : (
    <Button onClick={() => setArmed(true)}>{label}</Button>
  );
}

/** Settings' WhatsApp section: Orither's own client, the default, or WhatsApp Web. */
export function WhatsAppSettings() {
  const client = useClient();
  const { go } = useNav();
  if (!client) {
    return (
      <section className="pane settings-group">
        <div className="pane-head">
          <h2>WhatsApp</h2>
        </div>
        <OptionBones of={[[2, "choice"], [1, "choice"]]} />
      </section>
    );
  }
  const pick = (mode: Client["mode"]) => {
    if (mode !== client.mode) choose(mode).catch((error: unknown) => announce({ id: "whatsapp-choose", icon: TriangleAlert, title: "Not changed", detail: String(error), tone: "problem", lasts: 8_000 }));
  };
  const linked = client.me && [client.me.name, client.me.phone].filter(Boolean).join(" · ");

  return (
    <section className="pane settings-group">
      <div className="pane-head">
        <h2>WhatsApp</h2>
      </div>
      <div className="settings-options" role="radiogroup" aria-label="WhatsApp">
        <Choice value="native" picked={client.mode === "native"} title="Orither's own client" onPick={() => pick("native")} disabled={client.missing && client.mode === "web"}>
          {client.missing ? "Not in this copy of Orither." : "Chats drawn by Orither in your desktop's colours, with no browser behind them. Not WhatsApp's own program, so your account could be banned for using it."}
        </Choice>
        <Choice value="web" picked={client.mode === "web"} title="WhatsApp Web" onPick={() => pick("web")}>
          WhatsApp's own site, inside Orither. The safe choice.
        </Choice>
      </div>

      {client.mode === "native" && (
        <div className="settings-options wa-own">
          <div className="option">
            <MessageCircle size={18} />
            <strong>{client.linked ? `Linked as ${linked}` : "Not linked yet"}</strong>
            <p>{client.linked ? "Orither shows as a linked device on your phone." : "Link it from the WhatsApp page, with your phone at hand."}</p>
            {client.linked ? <Unlink /> : <Button onClick={() => go("whatsapp")}>Link</Button>}
          </div>
          <div className="option">
            <CheckCheck size={18} />
            <strong>Send read receipts</strong>
            <p>People see blue ticks once you read their messages here. Off, they don't, and chats you read are still read on your phone.</p>
            <Toggle on={client.receipts} label="Send read receipts" onChange={(receipts) => void call("whatsapp", "options", { receipts })} />
          </div>
          <div className="option">
            <Bell size={18} />
            <strong>Notify of new messages</strong>
            <p>Muted chats stay quiet, as on your phone. While it is linked, your phone's WhatsApp notifications don't show here.</p>
            <Toggle on={client.notify} label="Notify of new messages" onChange={(notify) => void call("whatsapp", "options", { notify })} />
          </div>
        </div>
      )}
      {client.mode === "web" && client.linked && (
        <div className="settings-options wa-own">
          <div className="option">
            <MessageCircle size={18} />
            <strong>Orither's own client is still linked, and off</strong>
            <p>{linked ? `As ${linked}. ` : ""}Unlink it to take Orither off your phone's linked devices.</p>
            <Unlink />
          </div>
        </div>
      )}
    </section>
  );
}
