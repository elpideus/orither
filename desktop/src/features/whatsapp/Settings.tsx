import { Bell, CheckCheck, Globe, MessageCircle, TriangleAlert } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";

import { announce } from "../../core/island";
import { call } from "../../core/link";
import { ease } from "../../core/motion";
import { useNav } from "../../core/nav";
import { Button, Toggle } from "../../ui/kit";
import { NOT_AFFILIATED, RISK, choose, useClient, type Client } from "./client";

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

/** Settings' WhatsApp section: WhatsApp Web, the default, or Orither's own client, after a warning. */
export function WhatsAppSettings() {
  const client = useClient();
  const { go } = useNav();
  const [picked, setPicked] = useState<Client["mode"]>();
  const [ticked, setTicked] = useState(false);
  if (!client) return null;
  const shown = picked ?? client.mode;
  // Chosen and understood before: no second warning.
  const warn = shown === "native" && client.mode === "web" && !(client.understood && client.linked);
  const pick = (mode: Client["mode"]) => {
    setPicked(mode);
    if (mode === "web" && client.mode === "native") void choose("web");
    if (mode === "native" && client.mode === "web" && client.understood && client.linked) void choose("native");
  };
  const link = async () => {
    await choose("native", true);
    setPicked(undefined);
    go("whatsapp");
  };
  const linked = client.me && [client.me.name, client.me.phone].filter(Boolean).join(" · ");

  return (
    <section className="pane settings-group">
      <div className="pane-head">
        <h2>WhatsApp</h2>
      </div>
      <div className="settings-options" role="radiogroup" aria-label="WhatsApp">
        <Choice value="web" picked={shown === "web"} title="WhatsApp Web" onPick={() => pick("web")}>
          WhatsApp's own site, inside Orither. The default, and the safe choice.
        </Choice>
        <Choice value="native" picked={shown === "native"} title="Orither's own client" onPick={() => pick("native")} disabled={client.missing && client.mode === "web"}>
          {client.missing ? "Not in this copy of Orither." : "Chats drawn by Orither in your desktop's colours, with no browser for WhatsApp Web behind them. Not made or approved by WhatsApp."}
        </Choice>
      </div>

      <AnimatePresence initial={false}>
        {warn && (
          <motion.div
            className="wa-risk"
            initial={{ opacity: 0, height: 0 }}
            animate={{ opacity: 1, height: "auto", transition: { duration: 0.24, ease: ease.out } }}
            exit={{ opacity: 0, height: 0, transition: { duration: 0.16, ease: ease.out } }}
          >
            <div className="wa-risk-inner">
              <TriangleAlert size={18} />
              <div>
                <strong>Your WhatsApp account could be banned</strong>
                <p>{RISK} WhatsApp Web stays here if you change your mind.</p>
                <label className="wa-tick">
                  <input type="checkbox" checked={ticked} onChange={(event) => setTicked(event.target.checked)} />I understand that WhatsApp could ban my account for this
                </label>
                <div className="wa-risk-actions">
                  <Button kind="quiet" onClick={() => setPicked(undefined)}>
                    Keep WhatsApp Web
                  </Button>
                  <Button kind="primary" disabled={!ticked} onClick={() => void link().catch((error: string) => announce({ id: "whatsapp-choose", icon: TriangleAlert, title: "Not linked", detail: String(error), tone: "problem", lasts: 8_000 }))}>
                    Link with your phone
                  </Button>
                </div>
                <p className="whatsapp-note dim">{NOT_AFFILIATED}</p>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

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
            <p>Muted chats stay quiet, as on your phone. Your phone's WhatsApp notifications don't show here meanwhile.</p>
            <Toggle on={client.notify} label="Notify of new messages" onChange={(notify) => void call("whatsapp", "options", { notify })} />
          </div>
        </div>
      )}
      {client.mode === "web" && client.linked && !warn && (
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
