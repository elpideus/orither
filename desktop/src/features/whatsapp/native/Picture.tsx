import { ExternalLink, FolderOpen, ImageOff, Play, RotateCw } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import { useNav } from "../../../core/nav";
import { bytes, clock } from "../../../ui/kit";
import { late } from "../../../ui/late";
import { Skeleton } from "../../../ui/Skeleton";
import { fileOf, type Media, type Message } from "../client";
import { attempt } from "./act";
import { UNSHOWABLE, forAnotherApp, needsFiles, useFile, useNear } from "./files";
import { useTalk } from "./talk";

const WIDEST = 330;
const TALLEST = 400;
const SMALLEST = 120;

/** The size a picture takes, known before it comes so that nothing jumps. */
export function sizeOf({ width, height, kind }: Media): { width: number; height: number } {
  if (!width || !height) return { width: 280, height: kind === "video" ? 158 : 210 };
  const scale = Math.min(1, WIDEST / width, TALLEST / height);
  return { width: Math.max(SMALLEST, Math.round(width * scale)), height: Math.max(SMALLEST, Math.round(height * scale)) };
}

export const thumbOf = (media: Media, type = "jpeg") => (media.thumb ? `data:image/${type};base64,${media.thumb}` : undefined);

/** The tiny picture that came with a message, soft, in place of the large one. */
export function Thumb({ media }: { media: Media }) {
  const src = thumbOf(media);
  return src ? <img className="wa-thumb" src={src} alt="" /> : null;
}

/** Hands a message's file to the computer's own app for it, fetching it first if need be. */
export function OpenOutside({ id, why, small }: { id: string; why?: string; small?: boolean }) {
  const { chat } = useTalk();
  const [busy, setBusy] = useState(false);
  const open = async () => {
    setBusy(true);
    await attempt("Not opened", "open", { chat, id });
    setBusy(false);
  };
  return (
    <button disabled={busy} aria-busy={busy} onClick={() => void open()} aria-label={small ? `Open in another app. ${why}` : undefined}>
      {busy ? <span className="waiting" /> : <ExternalLink size={14} />}
      {!small && "Open in another app"}
    </button>
  );
}

/** Why a file is not shown, with another try, or another app where that can help. */
export function Missing({ id, why, small, onAgain }: { id: string; why: string; small?: boolean; onAgain: () => void }) {
  const { go } = useNav();
  if (forAnotherApp(why)) {
    return (
      <div className="wa-missing" title={small ? why : undefined}>
        {!small && <p>{why}</p>}
        <OpenOutside id={id} why={why} small={small} />
      </div>
    );
  }
  return (
    <div className="wa-missing" title={small ? why : undefined}>
      <ImageOff size={20} strokeWidth={1.75} />
      {!small && <p>{why}</p>}
      <button onClick={onAgain} aria-label={small ? `Try again. ${why}` : undefined}>
        <RotateCw size={14} />
        {!small && "Try again"}
      </button>
      {needsFiles(why) && !small && (
        <button onClick={() => go("files")}>
          <FolderOpen size={14} />
          Turn on Files
        </button>
      )}
    </div>
  );
}

/**
 * A picture, or a video's first one, in a room of its own size: soft at once, then sharp. A video is
 * fetched when it is opened, since it may be large.
 */
export function Picture({ message, media, room, small, children }: { message: Message; media: Media; room?: { width: number; height: number }; small?: boolean; children?: ReactNode }) {
  const { chat, open } = useTalk();
  const file = useFile(chat, message);
  const box = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<"coming" | "shown" | "broken">("coming");
  const moving = media.kind === "video";
  const held = file.held?.state;
  useNear(box, !moving && !file.held, file.fetch);

  const what = moving ? "video" : "photo";
  const missing = file.held?.state === "failed" ? file.held.why : state === "broken" ? UNSHOWABLE : undefined;
  return (
    <div className="wa-picture" ref={box} data-id={message.id} style={room ?? sizeOf(media)} data-state={state} data-missing={Boolean(missing)}>
      {state !== "shown" && <Thumb media={media} />}
      {!moving && held === "here" && state !== "broken" && (
        <img
          className="wa-photo"
          src={fileOf(chat, message)}
          alt=""
          decoding="async"
          draggable={false}
          ref={late.ref}
          onLoad={(event) => {
            late.onLoad(event);
            if (!event.currentTarget.dataset.late) setState("shown");
          }}
          // The soft one stays under it until it is all there.
          onAnimationEnd={() => setState("shown")}
          onError={() => setState("broken")}
        />
      )}
      <button className="wa-picture-open" aria-label={`Open the ${what} from ${message.from}`} onClick={() => open(message.id)} />
      {missing ? (
        <Missing
          id={message.id}
          why={missing}
          small={small}
          onAgain={() => {
            setState("coming");
            file.fetch();
          }}
        />
      ) : moving ? (
        <>
          <span className="wa-play">
            <Play size={small ? 20 : 26} fill="currentColor" strokeWidth={0} />
          </span>
          <span className="wa-length num">
            {[media.seconds ? clock(media.seconds) : null, !small && media.size ? bytes(media.size) : null].filter(Boolean).join(" · ")}
          </span>
        </>
      ) : (
        held === "fetching" && !media.thumb && <Skeleton className="over" />
      )}
      {children}
    </div>
  );
}

const SHOWN = 4;
const GAP = 3;

/** Where each picture of an album goes, by how many there are: two side by side, three with a large one, four and more in a square. */
export function gridOf(count: number): { width: number; height: number }[] {
  const half = (WIDEST - GAP) / 2;
  if (count === 2) return [half, half].map((width) => ({ width, height: 220 }));
  if (count === 3) return [{ width: WIDEST, height: 200 }, ...[half, half].map((width) => ({ width, height: 130 }))];
  return Array.from({ length: SHOWN }, () => ({ width: half, height: half }));
}

/** Pictures and videos sent together. */
export function Album({ messages }: { messages: Message[] }) {
  const grid = gridOf(messages.length);
  const more = messages.length - grid.length;
  return (
    <div className="wa-album" style={{ width: WIDEST }} role="group" aria-label={`Album of ${messages.length}`}>
      {grid.map((room, index) => {
        const message = messages[index];
        return (
          <Picture key={`${message.id}/${message.media?.better}`} message={message} media={message.media!} room={room} small>
            {more > 0 && index === grid.length - 1 && <span className="wa-more num">+{more}</span>}
          </Picture>
        );
      })}
    </div>
  );
}
