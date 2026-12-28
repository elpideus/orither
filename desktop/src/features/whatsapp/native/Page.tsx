import { MessageCircle, RotateCw } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { useFront } from "../../../core/front";
import { call } from "../../../core/link";
import { useNav } from "../../../core/nav";
import { Button, Empty } from "../../../ui/kit";
import { onEscape } from "../../../ui/Menu";
import { rowOf } from "../../../ui/useRows";
import { NOT_AFFILIATED, choose, useNativeChats, useWantedChat, type Client, type NativeChat } from "../client";
import { LinkPage } from "../Link";
import { readable } from "../readable";
import { Welcome } from "../Welcome";
import { asked, attempt } from "./act";
import { ChatList } from "./ChatList";
import { Conversation, conversationBones } from "./Conversation";
import { forgetFailures } from "./files";
import { useLive } from "./live";
import { Picker } from "./Picker";
import { useChatMenu } from "./useChatMenu";

import "./list.css";
import "./conversation.css";
import "./carried.css";
import "./composer.css";
import "./floating.css";

/** A connection that comes back this soon was never worth a word. */
const SAID_AFTER = 3_000;

/** What the person sees while there is no connection: nothing at first, then that it is being made; or why there is none, and what they can do. */
function Connection({ client }: { client: Client }) {
  const [late, setLate] = useState(false);
  const away = client.state !== "online";
  useEffect(() => {
    setLate(false);
    if (!away) return;
    const timer = setTimeout(() => setLate(true), SAID_AFTER);
    return () => clearTimeout(timer);
  }, [away]);
  const failed = client.state === "failed";
  if (failed || (client.error && late)) {
    return (
      <div className="wa-connection" data-state="failed" role="alert">
        <p>
          <strong>{client.error ?? "WhatsApp is not connected."}</strong> {failed ? "Your chats are still here, but nothing new comes in." : "It starts again by itself in a moment."}
        </p>
        <span className="wa-connection-ways">
          <Button onClick={() => void attempt("Not connected", "connect", {})}>
            <RotateCw size={14} />
            Try again
          </Button>
          <Button kind="quiet" onClick={() => void choose("web")}>
            Use WhatsApp Web
          </Button>
        </span>
      </div>
    );
  }
  if (!away || !late) return null;
  return (
    <div className="wa-connection" role="status">
      <span className="waiting" />
      <p>Connecting to WhatsApp… What you write goes out once it is there.</p>
    </div>
  );
}

function Chats({ client }: { client: Client }) {
  const chats = useNativeChats();
  const [wanted, done] = useWantedChat();
  // The chat that is open is in the path, so that Back finds it again.
  const { rest: open, go } = useNav();
  const [message, setMessage] = useState<string>();
  const [writing, setWriting] = useState(false);
  /** Someone never written with, who is in no list of chats yet. */
  const [stranger, setStranger] = useState<NativeChat>();
  const front = useFront();
  useLive();

  // WhatsApp may come to know a chat by another of its ids while it is open.
  const known = (chat: string) => [...(chats ?? []), ...(stranger ? [stranger] : [])].find(({ id, ids }) => id === chat || ids.includes(chat));
  const selected = open ? known(open) : undefined;
  const show = useCallback(
    (chat: string, message?: string) => {
      go(`whatsapp/${chat}`, true);
      setMessage(message);
    },
    [go],
  );
  const close = useCallback(() => go("whatsapp", true), [go]);
  const list = useRef<HTMLElement>(null);
  /** With the keys, which go on in the list from the chat that was open. */
  const leave = () => {
    if (!list.current?.contains(document.activeElement)) rowOf(list.current, selected?.id ?? "")?.focus();
    close();
  };
  const write = async (id: string) => {
    const chat = known(id) ?? (await asked<NativeChat>("That chat did not open", "about", { chat: id }));
    if (!chat) return;
    if (!known(id)) setStranger(readable(chat));
    show(chat.id);
  };

  useEffect(() => {
    if (!wanted || !chats) return;
    show(wanted.chat, wanted.message);
    done();
  }, [wanted, chats, done, show]);
  useEffect(() => {
    if (client.state === "online") forgetFailures();
  }, [client.state]);
  const viewed = selected?.id ?? null;
  const menu = useChatMenu(chats, viewed, close);
  useEffect(() => void call("whatsapp", "viewing", { here: front, chat: front ? viewed : null }).catch(() => {}), [front, viewed]);
  useEffect(() => () => void call("whatsapp", "viewing", { here: false }).catch(() => {}), []);

  return (
    // Keys of what floats over the page are its own: it is not inside this element, though React's events pass through.
    <div className="split wa" onKeyDown={selected && ((event) => event.currentTarget.contains(event.target as Node) && onEscape(leave)(event))}>
      <section className="pane wa-list">
        <Connection client={client} />
        <ChatList ref={list} chats={chats} open={viewed} onOpen={show} onMenu={menu} onNew={() => setWriting(true)} />
      </section>
      <section className="pane wa-chat-pane">
        {selected ? (
          <Conversation key={selected.id} chat={selected} front={front} wanted={message} onWanted={() => setMessage(undefined)} onPerson={(id) => void write(id)} onMenu={selected === stranger ? undefined : menu} />
        ) : open && !chats ? (
          conversationBones
        ) : (
          <Empty icon={MessageCircle} title="Pick a chat">
            <p>Chats you open here are read on your phone too. Calls stay on your phone.</p>
            <p className="whatsapp-note">{NOT_AFFILIATED}</p>
          </Empty>
        )}
      </section>
      <Picker
        open={writing}
        title="Write to"
        onClose={() => setWriting(false)}
        onPick={([id]) => {
          setWriting(false);
          void write(id);
        }}
      />
    </div>
  );
}

/** The WhatsApp page while it is Orither's own client. */
export function NativePage({ client }: { client: Client }) {
  if (client.linked) return <Chats client={client} />;
  return client.understood && !client.missing ? <LinkPage client={client} /> : <Welcome client={client} />;
}
