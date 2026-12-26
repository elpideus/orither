import { ChevronRight, Copy, Download, FileText, MapPin, Smartphone, UserRound } from "lucide-react";
import { useRef, useState } from "react";

import { call } from "../../../core/link";
import { Button, bytes } from "../../../ui/kit";
import { useWritten } from "../../calls/contacts";
import { dialled } from "../../calls/number";
import { fileOf, type Media, type Message } from "../client";
import { openPage } from "../format";
import { attempt, save } from "./act";
import { useFile, useNear } from "./files";
import { Gif, Round } from "./Moving";
import { Missing, Picture, thumbOf } from "./Picture";
import { useTalk } from "./talk";
import { Voice } from "./Voice";

function Sticker({ message, media }: { message: Message; media: Media }) {
  const { chat } = useTalk();
  const file = useFile(chat, message);
  const box = useRef<HTMLDivElement>(null);
  const [broken, setBroken] = useState(false);
  useNear(box, !media.lottie && !file.held, file.fetch);
  const still = thumbOf(media, "png");
  const here = file.held?.state === "here" && !broken;
  return (
    <div className="wa-sticker" ref={box}>
      {here ? (
        <img src={fileOf(chat, message)} alt="Sticker" draggable={false} onError={() => setBroken(true)} />
      ) : still ? (
        <img src={still} alt="Sticker" draggable={false} />
      ) : file.held?.state === "failed" ? (
        <Missing id={message.id} why={file.held.why} onAgain={file.fetch} />
      ) : (
        (media.lottie || broken) && <span className="dim">Sticker</span>
      )}
    </div>
  );
}

/** "PDF", "DOCX", "ZIP": what a file is, by its name. */
const typeOf = (name: string | null | undefined) => /\.([a-z0-9]{1,5})$/i.exec(name ?? "")?.[1].toUpperCase();

function Document({ message, media }: { message: Message; media: Media }) {
  const { chat } = useTalk();
  const [busy, setBusy] = useState(false);
  const opens = media.mime?.startsWith("application/pdf");
  const during = async (doing: Promise<unknown>) => {
    setBusy(true);
    await doing;
    setBusy(false);
  };
  const told = [typeOf(media.name), media.pages ? `${media.pages} ${media.pages === 1 ? "page" : "pages"}` : null, media.size ? bytes(media.size) : null];
  return (
    <div className="wa-document" aria-busy={busy}>
      <FileText size={24} strokeWidth={1.5} />
      <span>
        <strong title={media.name ?? undefined}>{media.name || "Document"}</strong>
        <small className="num">{told.filter(Boolean).join(" · ")}</small>
      </span>
      {busy ? (
        <span className="waiting" aria-label="Loading" />
      ) : (
        <button className="wa-card-action" aria-label={`Save ${media.name || "the document"} in Downloads`} title="Save in Downloads" onClick={() => void during(save(chat, message.id))}>
          <Download size={17} />
        </button>
      )}
      {opens && (
        <button className="wa-card-foot" disabled={busy} onClick={() => void during(attempt("Not opened", "open", { chat, id: message.id }))}>
          Open
        </button>
      )}
    </div>
  );
}

function Place({ media }: { media: Media }) {
  const at = `${media.lat},${media.lng}`;
  const thumb = thumbOf(media);
  return (
    <div className="wa-place">
      {thumb && <img src={thumb} alt="" />}
      <span className="wa-card-words">
        <MapPin size={18} />
        <span>
          <strong>{media.live ? "Live location" : media.name || "Location"}</strong>
          <small>{media.live ? "It moves on your phone. This is where it started." : media.address || at}</small>
        </span>
      </span>
      <button className="wa-card-foot" onClick={() => openPage(`https://www.openstreetmap.org/?mlat=${media.lat}&mlon=${media.lng}#map=16/${media.lat}/${media.lng}`)}>
        Show on a map
      </button>
    </div>
  );
}

const SOME = 3;

function Contacts({ media }: { media: Media }) {
  const [all, setAll] = useState(false);
  const cards = media.contacts ?? [];
  const written = useWritten();
  return (
    <div className="wa-contacts">
      {cards.slice(0, all ? undefined : SOME).map(({ name, numbers }, index) => (
        <div key={index} className="wa-card-words">
          <UserRound size={20} strokeWidth={1.75} />
          <span>
            <strong>{name || "Contact"}</strong>
            {numbers.map((number) => (
              <button key={number} className="wa-number-copy num" title="Copy the number" onClick={() => void call("clipboard", "copy", { text: dialled(written(number)) })}>
                {written(number)}
                <Copy size={12} />
              </button>
            ))}
          </span>
        </div>
      ))}
      {!all && cards.length > SOME && (
        <button className="wa-card-foot" onClick={() => setAll(true)}>
          Show all {cards.length}
        </button>
      )}
    </div>
  );
}

/** A poll: how many chose each answer, who, and the person's own vote. */
function Poll({ message, media }: { message: Message; media: Media }) {
  const { chat } = useTalk();
  const [open, setOpen] = useState(false);
  const mine = message.votes.find((vote) => vote.mine)?.answers ?? [];
  const voters = message.votes.filter(({ answers }) => answers.length > 0);
  const vote = (answer: string) => {
    const chosen = mine.includes(answer) ? mine.filter((one) => one !== answer) : media.multiple ? [...mine, answer] : [answer];
    void attempt("Your vote was not sent", "vote", { chat, id: message.id, answers: chosen });
  };
  return (
    <div className="wa-poll">
      <strong>{media.question}</strong>
      <small>{media.multiple ? "Choose one or more" : "Choose one"}</small>
      {(media.answers ?? []).map((answer) => {
        const who = voters.filter(({ answers }) => answers.includes(answer));
        const share = voters.length ? who.length / voters.length : 0;
        return (
          <button key={answer} className="wa-answer" role={media.multiple ? "checkbox" : "radio"} aria-checked={mine.includes(answer)} onClick={() => vote(answer)}>
            <span className="wa-answer-mark" data-multiple={media.multiple} />
            <span className="wa-answer-words">{answer}</span>
            <span className="num">{who.length || ""}</span>
            <span className="wa-answer-bar">
              <span style={{ transform: `scaleX(${share})` }} />
            </span>
            {open && who.length > 0 && <small className="wa-answer-who">{who.map(({ from }) => from).join(", ")}</small>}
          </button>
        );
      })}
      {voters.length > 0 && (
        <button className="wa-card-foot" aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? "Hide who voted" : `Show who voted (${voters.length})`}
        </button>
      )}
    </div>
  );
}

/** A link's preview, as the sender's app made it. Orither asks the site for nothing. */
export function LinkCard({ link }: { link: NonNullable<Message["link"]> }) {
  const host = URL.canParse(link.url) ? new URL(link.url).hostname.replace(/^www\./, "") : link.url;
  return (
    <button className="wa-link-card-in" title={link.url} onClick={() => openPage(link.url)}>
      {link.thumb && <img src={`data:image/jpeg;base64,${link.thumb}`} alt="" />}
      <span>
        <strong>{link.title || host}</strong>
        {link.description && <small>{link.description}</small>}
        <small className="wa-link-host">{host}</small>
      </span>
      <ChevronRight size={16} />
    </button>
  );
}

/** Something only WhatsApp on the phone shows. */
export function Elsewhere({ what }: { what: string }) {
  return (
    <span className="wa-elsewhere">
      <Smartphone size={18} strokeWidth={1.75} />
      <span>
        {what}
        <small>Open it in WhatsApp on your phone</small>
      </span>
    </span>
  );
}

/** What a message carries beside its words. */
export function Carried({ message, media }: { message: Message; media: Media }) {
  const { chat } = useTalk();
  switch (media.kind) {
    case "image":
      return <Picture message={message} media={media} />;
    case "video":
      return media.round ? <Round message={message} media={media} /> : <Picture message={message} media={media} />;
    case "gif":
      return <Gif message={message} media={media} />;
    case "voice":
      return <Voice message={message} media={media} />;
    case "audio":
      return (
        <>
          <Voice message={message} media={media} />
          <Button kind="quiet" className="wa-card-foot" onClick={() => void save(chat, message.id)}>
            Save the sound
          </Button>
        </>
      );
    case "sticker":
      return <Sticker message={message} media={media} />;
    case "document":
      return <Document message={message} media={media} />;
    case "location":
      return <Place media={media} />;
    case "contact":
      return <Contacts media={media} />;
    case "poll":
      return <Poll message={message} media={media} />;
  }
}
