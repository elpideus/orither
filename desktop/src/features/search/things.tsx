import { CircleArrowUp, MessageSquareText, MonitorSmartphone, Phone, Plus, Send, Settings, Video, type LucideIcon } from "lucide-react";
import { type ReactNode, useMemo } from "react";

import { worth } from "../../core/frecency";
import { announce } from "../../core/island";
import { routeWords, select, usePeers, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { use, useUses } from "../../core/usage";
import { Avatar } from "../../ui/kit";
import { pages } from "../../ui/Sidebar";
import { viewScreen } from "../apps/screen";
import { Icon, launch, useApps, useAppUses, useIntegrated } from "../apps/shared";
import { contactPicture, useContacts, useWritten, type Contact } from "../calls/contacts";
import { dialNumber, placeCall } from "../calls/state";
import { useTextChats, useWhatsAppChats, type Conversation } from "../chats";
import { DevicePicture } from "../devices/DevicePicture";
import { editLook } from "../devices/editing";
import { sendFiles } from "../files/send";
import { categories, categoryOf, settingIds, settingPath, settings } from "../settings/registry";
import { updates } from "../updates";
import { arrange, index, query, rank, type Candidate, type Ranked, type Subject } from "./rank";

/** Something the search finds, and what Enter does with it. */
export interface Thing extends Subject {
  id: string;
  detail?: string;
  picture: ReactNode;
  /** What Enter does, in a word. */
  verb: string;
  run?: () => void;
  /** Another thing to do with it, on Alt+Enter. */
  second?: { verb: string; run: () => void };
  /** What can be done with a person. Enter shows it, so that nobody is called by accident. */
  inside?: Thing[];
}

export interface Group {
  title: string;
  results: Ranked<Thing>[];
}

interface Source {
  title: string;
  limit: number;
  things: Candidate<Thing>[];
}

const glyph = (Glyph: LucideIcon) => (
  <span className="found-glyph">
    <Glyph size={17} />
  </span>
);

const problem = (error: unknown) => announce({ id: "search", icon: Phone, title: "That call did not start", detail: String(error), tone: "problem", lasts: 12_000 });

function personThing(contact: Contact, chats: Conversation[], written: (number: string) => string, go: (path: string) => void): Thing {
  const picture = <Avatar name={contact.name} src={contactPicture(contact)} size={28} />;
  const inside: Thing[] = [
    ...contact.numbers.map(({ number, label }) => ({ id: `call/${number}`, title: `Call ${written(number)}`, detail: label, picture: glyph(Phone), verb: "Call", run: () => void dialNumber(number).catch(problem) })),
    ...contact.apps.map((app) => ({
      id: `place/${app.data}`,
      title: `${app.appLabel} ${app.video ? "video call" : "call"}`,
      picture: glyph(app.video ? Video : Phone),
      verb: "Call",
      run: () => void placeCall(app.data).catch(problem),
    })),
    ...chats.map((chat) => ({
      id: `chat/${chat.from}/${chat.id}`,
      title: `Open the chat in ${chat.from}`,
      detail: chat.last,
      picture: glyph(MessageSquareText),
      verb: "Open",
      run: () => {
        chat.want();
        go(chat.page);
      },
    })),
  ];
  return { id: `person/${contact.id}`, title: contact.name, numbers: contact.numbers.map(({ number }) => number), detail: contact.numbers[0] && written(contact.numbers[0].number), picture, verb: "Call or message", inside };
}

/** Everything that can be found now, in the order its kinds show. */
function useSources(): Source[] {
  const { go } = useNav();
  const phone = usePhone();
  const phones = usePeers();
  const apps = useApps().data;
  const appUses = useAppUses();
  const uses = useUses("things");
  const [integrated] = useIntegrated();
  const contacts = useContacts().data;
  const written = useWritten();
  const { chats: whatsapp } = useWhatsAppChats();
  const { chats: texts } = useTextChats();
  const online = phone?.online ?? false;

  // Names are taken apart only when they change, not on every key.
  const appThings = useMemo(() => {
    const now = Date.now();
    return (apps ?? []).map((app): Candidate<Thing> => {
      const here = { verb: "Open in a window", run: () => void launch(app, true) };
      const there = { verb: "Open on the phone", run: () => void launch(app, false) };
      const [first, second] = integrated ? [here, there] : [there, here];
      return {
        item: { id: `app/${app.package}`, title: app.label, picture: <Icon app={app} size={28} />, verb: first.verb, run: first.run, second },
        indexed: index({ title: app.label }),
        worth: worth(appUses[app.package], now),
      };
    });
  }, [apps, appUses, integrated]);

  const candidates = (things: Thing[]) => things.map((item): Candidate<Thing> => ({ item, indexed: index(item), worth: worth(uses[item.id], Date.now()) }));

  const chatKey = [...whatsapp, ...texts].map((chat) => `${chat.id}${chat.name}${chat.last}`).join("|");
  const people = useMemo(() => {
    const chats = [...whatsapp, ...texts];
    return candidates((contacts ?? []).map((contact) => personThing(contact, chats.filter(({ name }) => name === contact.name), written, go)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [contacts, chatKey, written, uses, go]);

  const conversations = useMemo(
    () =>
      candidates(
        [...whatsapp, ...texts].map((chat) => ({
          id: `chat/${chat.from}/${chat.id}`,
          title: chat.name,
          detail: chat.from === "WhatsApp" ? "WhatsApp" : "Text messages",
          picture: <Avatar name={chat.name} src={chat.picture} group={chat.group} size={28} />,
          verb: "Open chat",
          run: () => {
            chat.want();
            go(chat.page);
          },
        })),
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [chatKey, uses, go],
  );

  const options = useMemo(
    () =>
      candidates([
        ...settingIds.map((id) => ({ id: `setting/${id}`, title: settings[id].title, also: [...settings[id].also, "settings"], detail: categoryOf(id).title, picture: glyph(categoryOf(id).icon), verb: "Open", run: () => go(settingPath(id)) })),
        ...categories.map(({ id, title, icon, also }) => ({ id: `category/${id}`, title, also: [...(also ?? []), "settings"], detail: "Settings", picture: glyph(icon), verb: "Open", run: () => go(`settings/${id}`) })),
      ]),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [uses, go],
  );

  const actions = useMemo(() => {
    const list: Thing[] = [];
    if (online) {
      list.push({ id: "action/screen", title: "View screen", also: ["mirror", "control", "phone screen", "show"], detail: phone?.device.name, picture: glyph(MonitorSmartphone), verb: "Open", run: () => void viewScreen() });
      list.push({ id: "action/send", title: "Send files", also: ["upload", "share", "file", "to phone"], detail: `To ${phone?.device.name}`, picture: glyph(Send), verb: "Choose files", run: () => void sendFiles().catch(() => {}) });
    }
    for (const other of phones ?? []) {
      if (other.id !== phone?.id) list.push({ id: `action/phone/${other.id}`, title: `Switch to ${other.device.name}`, also: ["phone", "change"], detail: routeWords(other), picture: <DevicePicture phone={other} size={28} />, verb: "Switch", run: () => void select(other.id) });
    }
    if (phone) list.push({ id: "action/look", title: "Change name and picture", also: ["rename", "brand", "model", "icon", "photo", "phone"], detail: phone.device.name, picture: <DevicePicture phone={phone} size={28} />, verb: "Change", run: () => editLook(phone.id) });
    list.push({ id: "action/link", title: "Link a phone", also: ["pair", "add", "connect", "cable", "usb"], picture: glyph(Plus), verb: "Open", run: () => go("link") });
    list.push({
      id: "action/update",
      title: "Check for updates",
      also: ["upgrade", "version"],
      picture: glyph(CircleArrowUp),
      verb: "Check",
      run: () => {
        void updates.check();
        go("settings/updates");
      },
    });
    for (const page of pages()) list.push({ id: `page/${page.id}`, title: page.title, also: page.id === "home" ? ["notifications"] : [], detail: "Page", picture: glyph(page.icon), verb: "Go", run: () => go(page.id) });
    list.push({ id: "page/settings", title: "Settings", also: ["preferences", "options"], detail: "Page", picture: glyph(Settings), verb: "Go", run: () => go("settings") });
    return candidates(list);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [online, phone?.id, phone?.device.name, phones, uses, go]);

  return [
    { title: "Apps", limit: 8, things: appThings },
    { title: "People", limit: 5, things: people },
    { title: "Chats", limit: 4, things: conversations },
    { title: "Settings", limit: 5, things: options },
    { title: "Actions", limit: 5, things: actions },
  ];
}

/** What `typed` finds, in groups. */
export function useFound(typed: string): Group[] {
  const sources = useSources();
  return useMemo(() => {
    const asked = query(typed);
    return arrange(sources.map(({ title, limit, things }) => ({ title, results: rank(asked, things, limit) })));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [typed, ...sources.map(({ things }) => things)]);
}

const LATELY = 6;

/** Before anything is typed: the apps used most lately, and what can be done with the phone. */
export function useSuggested(): Group[] {
  const sources = useSources();
  const things = (title: string) => sources.find((source) => source.title === title)?.things ?? [];
  const plain = (candidates: Candidate<Thing>[]) => candidates.map(({ item }) => ({ item, tier: 0, marks: [] }));
  const apps = [...things("Apps")].filter((app) => app.worth > 0).sort((a, b) => b.worth - a.worth);
  const actions = things("Actions").filter(({ item }) => item.id.startsWith("action/"));
  return [
    { title: "Used lately", results: plain(apps.slice(0, LATELY)) },
    { title: "Actions", results: plain(actions) },
  ].filter(({ results }) => results.length > 0);
}

/** Does what Enter, or Alt+Enter, does with a thing. */
export function act(thing: Thing, second = false) {
  // Apps count their own uses, wherever they are opened from.
  if (!thing.id.startsWith("app/")) use("things", thing.id);
  if (second && thing.second) thing.second.run();
  else thing.run?.();
}
