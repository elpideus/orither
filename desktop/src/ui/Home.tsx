import { MonitorSmartphone, Send } from "lucide-react";
import { motion } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";

import { usePhone, useRemoved } from "../core/link";
import { spring } from "../core/motion";
import { useNav } from "../core/nav";
import { AppGrid } from "../features/apps/AppGrid";
import { viewScreen } from "../features/apps/screen";
import { ChatList, useNewestChats } from "../features/chats";
import { DevicePicture } from "../features/devices/DevicePicture";
import { sendFiles } from "../features/files/send";
import { KeptApart } from "../features/firewall/FirewallNotice";
import { NotificationList, useNotifications } from "../features/notifications/List";
import { homeField } from "../features/search/panel";
import { SearchBox } from "../features/search/SearchBox";
import { useOff } from "./Access";
import { Back } from "./Back";
import { Button, Empty, Notice } from "./kit";
import { useAtLeast } from "./useAtLeast";
import "./Home.css";

/** Typing anywhere on Home is a search: the letter goes into the field, which was not focused yet. */
function useTypeToSearch() {
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    homeField.current = field.current;
    const typed = (event: KeyboardEvent) => {
      const letter = event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.altKey && !event.metaKey;
      if (!letter || document.activeElement?.matches("input, textarea") || document.querySelector(".popover")) return;
      field.current?.focus();
    };
    window.addEventListener("keydown", typed);
    return () => {
      homeField.current = null;
      window.removeEventListener("keydown", typed);
    };
  }, []);
  return field;
}

/** Home: a search for everything, the apps used most, and what is new. */
export function Home() {
  const phone = usePhone();
  const removed = useRemoved(phone);
  const { go } = useNav();
  const field = useTypeToSearch();
  const [searching, setSearching] = useState(false);
  const leave = useCallback(() => field.current?.blur(), [field]);
  const notes = useNotifications();
  const newest = useNewestChats();
  const off = useOff("notifications");
  // On a large screen the apps are a column of their own, beside what is new.
  const wide = useAtLeast(2200);
  const quiet = notes.all.length === 0 && !notes.loading && newest.chats.length === 0 && !newest.loading && newest.allowed && !off;
  // What is under a notice glides when it comes and goes. Nothing else moves it, least of all what loads.
  const glides = { layout: "position", layoutDependency: `${phone?.id}/${phone?.online}/${removed}/${quiet}`, transition: spring.glide } as const;
  return (
    <div className="page home" data-searching={searching} data-wide={wide}>
      <h1 className="unseen">Home</h1>
      <SearchBox
        field={field}
        placeholder="Search apps, people, chats and settings"
        onTyped={setSearching}
        onLeave={leave}
        lead={<Back />}
        tools={
          <>
            <Button onClick={() => void viewScreen()} disabled={!phone?.online}>
              <MonitorSmartphone size={16} />
              View screen
            </Button>
            <Button onClick={() => void sendFiles().catch(() => {})} disabled={!phone?.online}>
              <Send size={15} />
              Send files
            </Button>
          </>
        }
      />
      {!searching && (
        <div className="page-body" data-quiet={quiet}>
          {phone && !phone.online && !removed && (
            <Notice picture={<DevicePicture phone={phone} size={28} />}>
              <strong>{phone.device.name} is not connected.</strong> Orither connects by itself when the phone is near or online.
            </Notice>
          )}
          {phone && removed && (
            <Notice picture={<DevicePicture phone={phone} size={28} />} action={<Button onClick={() => go("link/cable")}>Set it up again</Button>}>
              <strong>Orither is not on {phone.device.name} any more.</strong> What you chose for this phone here stays.
            </Notice>
          )}
          {phone && <KeptApart key={phone.id} phone={phone} />}
          <motion.div {...glides} className="home-apps">
            {wide && <h2>Apps</h2>}
            <AppGrid rows={wide ? 6 : quiet ? 4 : 2} />
          </motion.div>
          {quiet ? (
            <Empty title="Nothing new">
              <p>Notifications and chats show here as they arrive.</p>
            </Empty>
          ) : (
            <motion.div {...glides} className="home-columns">
              <NotificationList notes={notes} />
              <ChatList newest={newest} />
            </motion.div>
          )}
        </div>
      )}
    </div>
  );
}
