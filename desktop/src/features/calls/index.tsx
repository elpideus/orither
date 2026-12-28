import { Delete, Phone, PhoneIncoming, PhoneMissed, PhoneOutgoing, Video, type LucideIcon } from "lucide-react";
import { memo, useDeferredValue, useMemo, useState } from "react";

import type { Feature } from "../../core/feature";
import { useCall, useNotice, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { OffNotice, OffPage, useOff } from "../../ui/Access";
import { Avatar, Button, Empty, IconButton, Loaded, PageHead, Search, Segmented, when } from "../../ui/kit";
import { menuOf } from "../../ui/Menu";
import { Bone, filling, Skeleton, times, uneven, Words } from "../../ui/Skeleton";
import { useAtLeast } from "../../ui/useAtLeast";
import { index, query, rank } from "../search/rank";
import { contactPicture, useContacts, useFollowNumbers, useWritten, type Contact } from "./contacts";
import { usePeopleEntries } from "./entries";
import { dialNumber, placeCall, useCallSound, useFollowCalls, useSims } from "./state";
import { MicrophoneSettings, TalkSwitch } from "./SoundSwitch";
import "./calls.css";

interface Recent {
  number: string;
  name: string | null;
  type: "incoming" | "outgoing" | "missed" | "rejected" | "blocked" | "voicemail";
  date: number;
  duration: number;
}

const KEYS = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"];
const LETTERS: Record<string, string> = { "2": "ABC", "3": "DEF", "4": "GHI", "5": "JKL", "6": "MNO", "7": "PQRS", "8": "TUV", "9": "WXYZ", "0": "+" };

function Dialer({ disabled }: { disabled: boolean }) {
  const phone = usePhone();
  const [number, setNumber] = useState("");
  const [problem, setProblem] = useState<string>();
  const { sims, sim, pick } = useSims();
  const sound = useCallSound(phone?.id);
  const dial = () => {
    if (!number.trim() || disabled) return;
    setProblem(undefined);
    dialNumber(number.trim(), sim).then(() => setNumber(""), setProblem);
  };
  return (
    <section className="dialer island" aria-label="Dial a number">
      <div className="dialer-number">
        <input
          className="num"
          value={number}
          placeholder="Number"
          inputMode="tel"
          aria-label="Number to call"
          onChange={(event) => setNumber(event.target.value.replace(/[^\d+*#\s()-]/g, ""))}
          onKeyDown={(event) => event.key === "Enter" && dial()}
        />
        {number && <IconButton icon={Delete} label="Delete a digit" onClick={() => setNumber(number.slice(0, -1))} />}
      </div>
      <div className="keypad">
        {KEYS.map((key) => (
          <button key={key} type="button" onClick={() => setNumber(number + key)}>
            <span className="num">{key}</span>
            <small>{LETTERS[key]}</small>
          </button>
        ))}
      </div>
      {sims.length > 1 && sim && <Segmented label="Call from" value={sim} options={sims.map(({ id, label }) => ({ value: id, label }))} onChange={pick} />}
      <Button kind="primary" onClick={dial} disabled={!number.trim() || disabled}>
        <Phone size={15} />
        Call
      </Button>
      {problem && <p className="problem">{problem}</p>}
      {sound &&
        (sound.can ? (
          <div className="dialer-sound">
            <span className="dim">Talk on</span>
            <TalkSwitch sound={sound} />
          </div>
        ) : (
          <>
            <p className="dim">Calls stay on your phone. {sound.detail}</p>
            {sound.why === "microphone" && <MicrophoneSettings />}
          </>
        ))}
    </section>
  );
}

/** Calls or people before they are there, in as many columns as they come in. */
function CallBones({ people = false }: { people?: boolean }) {
  const columns = people ? Math.max(1, Math.floor(window.innerWidth / 416)) : 1;
  return (
    <Skeleton className={people ? "page-body calls-list calls-contacts" : "page-body calls-list"} open="down">
      {times(filling(52) * columns, (at) => (
        <div key={at} className="calls-row">
          {people ? <Bone round width={32} /> : <Bone round width={16} style={{ margin: "0 2px" }} />}
          <div>
            <strong>
              <Words wide={`${uneven(at, 6, 13)}rem`} />
            </strong>
            <p>
              <Words wide={`${uneven(at + 5, 7, 12)}rem`} />
            </p>
          </div>
          {!people && (
            <time>
              <Words wide="2.5rem" />
            </time>
          )}
          <Bone round width={16} style={{ margin: "calc((var(--control) - 16px) / 2)" }} />
        </div>
      ))}
    </Skeleton>
  );
}

const RECENT: Record<Recent["type"], [LucideIcon, string]> = {
  incoming: [PhoneIncoming, "Answered"],
  outgoing: [PhoneOutgoing, "Called"],
  missed: [PhoneMissed, "Missed"],
  rejected: [PhoneMissed, "Declined"],
  blocked: [PhoneMissed, "Blocked"],
  voicemail: [PhoneIncoming, "Voicemail"],
};

function Recents() {
  const recents = useCall<Recent[]>("calls", "recents", { limit: 80 });
  const written = useWritten();
  const { sim } = useSims();
  const entries = usePeopleEntries(recents.away);
  const [problem, setProblem] = useState<string>();
  useNotice("calls", "changed", recents.reload);
  useNotice("access", "changed", recents.reload);
  return (
    <Loaded remote={recents} skeleton={<CallBones />}>
      {(list) =>
        list.length === 0 ? (
          <Empty title="No calls yet">
            <p>Calls you make and receive show here.</p>
          </Empty>
        ) : (
          <ul className="page-body calls-list shown fills" data-away={recents.away}>
            {problem && <li className="problem">{problem}</li>}
            {list.map((recent) => {
              const [Icon, word] = RECENT[recent.type];
              const number = written(recent.number);
              const who = recent.name ?? number;
              return (
                <li key={`${recent.date}${recent.number}`} className="calls-row" {...menuOf(who, () => entries([recent.number], recent))}>
                  <Icon size={16} data-missed={recent.type === "missed"} />
                  <div>
                    <strong dir="auto" className="selectable">{who}</strong>
                    <p>
                      {word}
                      {recent.name && <span className="selectable num"> · {number}</span>}
                    </p>
                  </div>
                  <time className="num">{when(recent.date)}</time>
                  <IconButton icon={Phone} label={`Call ${who}`} disabled={recents.away} onClick={() => void dialNumber(recent.number, sim).then(() => setProblem(undefined), setProblem)} />
                </li>
              );
            })}
          </ul>
        )
      }
    </Loaded>
  );
}

function ContactRow({ contact, sim, away, entries }: { contact: Contact; sim: string | undefined; away: boolean; entries: ReturnType<typeof usePeopleEntries> }) {
  const [problem, setProblem] = useState<string>();
  const [first] = contact.numbers;
  const written = useWritten();
  return (
    <li className="calls-row" {...menuOf(contact.name, () => entries(contact.numbers.map(({ number }) => number), contact))}>
      <Avatar name={contact.name} src={contactPicture(contact)} size={32} />
      <div>
        <strong dir="auto" className="selectable">{contact.name}</strong>
        <p className={problem ? "problem" : "num selectable"}>{problem ?? (first && written(first.number))}</p>
      </div>
      {contact.apps.map((app) => (
        <Button key={app.data} kind="quiet" disabled={away} onClick={() => void placeCall(app.data).catch(setProblem)} aria-label={`${app.appLabel} ${app.video ? "video call" : "call"} with ${contact.name}`}>
          {app.video && <Video size={15} />}
          {app.appLabel}
        </Button>
      ))}
      {first && <IconButton icon={Phone} label={`Call ${contact.name}`} disabled={away} onClick={() => void dialNumber(first.number, sim).catch(setProblem)} />}
    </li>
  );
}

interface People {
  list: Contact[];
  sim: string | undefined;
  away: boolean;
}

const ContactRows = memo(function ContactRows({ list, sim, away }: People) {
  const entries = usePeopleEntries(away);
  return list.map((contact) => <ContactRow key={contact.id} contact={contact} sim={sim} away={away} entries={entries} />);
});

const AT_ONCE = 60;

/** They may be thousands: the first are there at once, and neither a click nor a key waits for the rest. */
function ContactList({ list, sim, away }: People) {
  const drawn = useDeferredValue(list, list.slice(0, AT_ONCE));
  return (
    <ul className="page-body calls-list calls-contacts shown fills" data-away={away}>
      <ContactRows list={drawn} sim={sim} away={away} />
    </ul>
  );
}

function Contacts({ search }: { search: string }) {
  const { sim } = useSims();
  const contacts = useContacts();
  const off = useOff("contacts");
  const indexed = useMemo(() => (contacts.data ?? []).map((contact) => ({ item: contact, indexed: index({ title: contact.name, numbers: contact.numbers.map(({ number }) => number) }), worth: 0 })), [contacts.data]);
  const shown = useMemo(() => (search.trim() ? rank(query(search), indexed, indexed.length).map(({ item }) => item) : indexed.map(({ item }) => item)), [indexed, search]);
  if (off) return <OffPage access={off} />;
  return (
    <Loaded remote={contacts} skeleton={<CallBones people />}>
      {() =>
        shown.length ? (
          <ContactList list={shown} sim={sim} away={contacts.away} />
        ) : (
          <Empty title={search.trim() ? `Nobody called “${search.trim()}”` : "No contacts on this phone"} />
        )
      }
    </Loaded>
  );
}

function Page() {
  const { rest, go } = useNav();
  const phone = usePhone();
  const off = useOff("calls");
  const [search, setSearch] = useState("");
  const list = rest === "contacts" || search ? "contacts" : "recents";
  // On a large screen both are there at once, and there is nothing to choose.
  const both = useAtLeast(1800);
  return (
    <div className="calls-page" data-both={both}>
      <div className="page">
        <PageHead title="Calls">
          <Search value={search} onChange={setSearch} placeholder="Search contacts" />
          {!both && (
            <Segmented
              label="Show"
              value={list}
              options={[
                { value: "recents", label: "Recent" },
                { value: "contacts", label: "Contacts" },
              ]}
              onChange={(next) => {
                setSearch("");
                go(next === "contacts" ? "calls/contacts" : "calls", true);
              }}
            />
          )}
        </PageHead>
        {off && <OffNotice access={off} />}
        {both ? (
          <div className="calls-both">
            <section className="pane" aria-labelledby="calls-recent">
              <h2 id="calls-recent">Recent</h2>
              <Recents />
            </section>
            <section className="pane" aria-labelledby="calls-contacts">
              <h2 id="calls-contacts">Contacts</h2>
              <Contacts search={search} />
            </section>
          </div>
        ) : list === "recents" ? (
          <Recents />
        ) : (
          <Contacts search={search} />
        )}
      </div>
      <Dialer disabled={!phone?.online || off !== undefined} />
    </div>
  );
}

function Ambient() {
  useFollowCalls();
  useFollowNumbers();
  return null;
}

export const calls: Feature = { id: "calls", title: "Calls", icon: Phone, Page, tab: true, Ambient };
