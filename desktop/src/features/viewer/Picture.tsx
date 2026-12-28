import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from "react";

import { useSlow } from "../../ui/kit";
import { Bone, Skeleton } from "../../ui/Skeleton";
import { Cannot, Lost } from "./Cannot";
import { needsPhone, type Shown } from "./kind";
import { closest, factorOf, fitted, isNotch, kept, WHOLE, zoomed, type Look, type Size } from "./look";
import { itself, madeShowable, whyNot } from "./phone";
import { type Stage, STEP, Zoom } from "./Tools";

/** How long one stays with a picture before all of it is asked for, so that leafing through many does not ask for each. */
const STAYS = 140;
/** How large the small pictures are asked for. One that is smaller is of a picture as small as that. */
const SMALL = 256;

/** What a small picture says about how large the whole one is, until that is here. */
const guessed = ({ width, height }: Size): Size => {
  const scale = Math.max(width, height) < SMALL ? 1 : 8192 / Math.max(width, height);
  return { width: width * scale, height: height * scale };
};

/** The place of one of which nothing is known yet, lying as most photos do. */
const UNSEEN: Size = { width: 4000, height: 3000 };

type Way = "itself" | "made" | "none";

interface Props extends Stage {
  item: Shown;
  /** How large its small picture is, if the page behind shows it already. */
  small?: Size;
  onReady: () => void;
}

/** A picture: the small one at once, the whole one as soon as it is here. */
export function Picture({ item, small: known, peer, online, room, active, tools, keys, swipe, onReady }: Props) {
  const stage = useRef<HTMLDivElement>(null);
  const [small, setSmall] = useState<Size | undefined>(known);
  const [whole, setWhole] = useState<Size>();
  /** The whole one has come in over the small one. */
  const [settled, setSettled] = useState(false);
  const [way, setWay] = useState<Way>(() => (needsPhone(item) ? "made" : "itself"));
  const [why, setWhy] = useState<string>();
  const [wanted, setWanted] = useState(false);
  const [tried, setTried] = useState(0);
  const [look, setLook] = useState<Look>(WHOLE);
  const [glides, setGlides] = useState(false);
  const shows = !why && way !== "none";
  const slow = useSlow(active && online && !whole && shows, 500);

  useEffect(() => {
    if (wanted) return;
    // One beside it is only here once the one looked at is.
    const timer = setTimeout(() => setWanted(true), active ? STAYS : 0);
    return () => clearTimeout(timer);
  }, [active, wanted]);

  const real = whole ?? (small && guessed(small));
  const fit = real && fitted(real, room, look.turns);
  const most = real && fit ? closest(real, fit) : 1;

  // Whoever comes back to it finds all of it.
  useLayoutEffect(() => {
    if (active) return;
    setLook(WHOLE);
    setGlides(false);
  }, [active]);

  const to = (next: (look: Look) => Look, glide: boolean) => {
    if (!fit) return;
    setGlides(glide);
    setLook((look) => kept(next(look), fit, room));
  };
  const by = (factor: number, at = { x: 0, y: 0 }, glide = true) => to((look) => zoomed(look, factor, at, most), glide);
  /** Its own dots, one for each of the screen's, or twice as close for one that is no larger than its place. */
  const close = real && fit ? Math.max(1, real.width / fit.width / devicePixelRatio) : 1;
  const actual = close > 1.05 ? close : 2;
  const isWhole = look.scale === 1;
  const either = (at?: { x: number; y: number }) => to((look) => (look.scale === 1 ? zoomed(look, actual, at ?? { x: 0, y: 0 }, most) : { ...WHOLE, turns: look.turns }), true);
  const turn = (quarters: number) => to((look) => ({ ...WHOLE, turns: look.turns + quarters }), true);

  const middle = ({ clientX, clientY }: { clientX: number; clientY: number }) => {
    const box = stage.current!.getBoundingClientRect();
    return { x: clientX - box.left - box.width / 2, y: clientY - box.top - box.height / 2 };
  };

  const wheel = (event: WheelEvent) => {
    event.preventDefault();
    if (event.ctrlKey || isNotch(event)) by(factorOf(event), middle(event), isNotch(event));
    else if (isWhole) swipe(event);
    else to((look) => ({ ...look, x: look.x - event.deltaX, y: look.y - event.deltaY }), false);
  };
  const latest = useRef(wheel);
  latest.current = wheel;
  useEffect(() => {
    // React's own would not let the page keep still.
    const turned = (event: WheelEvent) => latest.current(event);
    const element = stage.current!;
    element.addEventListener("wheel", turned, { passive: false });
    return () => element.removeEventListener("wheel", turned);
  }, []);

  useEffect(() => {
    if (!active) return;
    const mine = ({ key, shiftKey }: KeyboardEvent) => {
      if (key === "+" || key === "=") by(STEP);
      else if (key === "-") by(1 / STEP);
      else if (key === "0") to((look) => ({ ...WHOLE, turns: look.turns }), true);
      else if (key === "1") to((look) => zoomed({ ...WHOLE, turns: look.turns }, actual, { x: 0, y: 0 }, most), true);
      else if (key.toLowerCase() === "r") turn(shiftKey ? -1 : 1);
      else return false;
      return true;
    };
    keys.current = mine;
    return () => {
      if (keys.current === mine) keys.current = null;
    };
  });

  // One finger or the mouse takes it along, two fingers take it closer.
  const fingers = useRef(new Map<number, { x: number; y: number }>());
  const [held, setHeld] = useState(false);
  const down = (event: PointerEvent) => {
    if (event.button !== 0 || (isWhole && event.pointerType === "mouse")) return;
    stage.current!.setPointerCapture(event.pointerId);
    fingers.current.set(event.pointerId, middle(event));
    setHeld(true);
  };
  const move = (event: PointerEvent) => {
    const before = fingers.current.get(event.pointerId);
    if (!before) return;
    const after = middle(event);
    const other = [...fingers.current].find(([id]) => id !== event.pointerId)?.[1];
    fingers.current.set(event.pointerId, after);
    if (other) {
      const apart = (from: { x: number; y: number }) => Math.hypot(from.x - other.x, from.y - other.y);
      by(apart(after) / Math.max(1, apart(before)), { x: (after.x + other.x) / 2, y: (after.y + other.y) / 2 }, false);
    } else to((look) => ({ ...look, x: look.x + after.x - before.x, y: look.y + after.y - before.y }), false);
  };
  const up = (event: PointerEvent) => {
    fingers.current.delete(event.pointerId);
    setHeld(fingers.current.size > 0);
  };

  const failed = async () => {
    if (!online) return;
    const reason = await whyNot(item, peer);
    if (reason) setWhy(reason);
    else setWay((way) => (way === "itself" ? "made" : "none"));
  };
  // What failed while the phone was away is asked for again once it is back.
  const was = useRef(online);
  useEffect(() => {
    if (online && !was.current && !whole) {
      setWhy(undefined);
      setWay(needsPhone(item) ? "made" : "itself");
      setTried((times) => times + 1);
    }
    was.current = online;
  }, [online, whole, item]);

  return (
    <div ref={stage} className="look" data-near={!isWhole} data-moved={!isWhole || look.turns % 4 !== 0} data-held={held} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
      {shows && (
        <div data-place className="look-place" style={{ width: fit?.width ?? 0, height: fit?.height ?? 0 }}>
          <div className="look-picture" data-glides={glides} style={{ transform: `translate(${look.x}px, ${look.y}px) rotate(${look.turns * 90}deg) scale(${look.scale})` }} onDoubleClick={(event) => either(middle(event))}>
            {!settled && item.small && <img src={item.small} alt="" decoding="sync" draggable={false} onLoad={({ currentTarget: { naturalWidth: width, naturalHeight: height } }) => setSmall({ width, height })} />}
            {wanted && (
              <img
                key={`${way} ${tried}`}
                src={way === "made" ? madeShowable(item, peer) : itself(item, peer)}
                alt={item.name}
                draggable={false}
                data-coming={!whole}
                onTransitionEnd={() => setSettled(true)}
                onLoad={({ currentTarget: image }) => {
                  const shown = () => {
                    setWhole({ width: image.naturalWidth, height: image.naturalHeight });
                    onReady();
                  };
                  // Ready to be drawn, or there would be a moment with nothing.
                  image.decode().then(shown, shown);
                }}
                onError={() => void failed()}
              />
            )}
          </div>
        </div>
      )}
      {shows && online && !real && (
        <Skeleton className="look-coming">
          <Bone {...fitted(UNSEEN, room)} />
        </Skeleton>
      )}
      {why && <Lost item={item} why={why} online={online} />}
      {!why && way === "none" && (
        <Cannot item={item} title="This picture does not show here" online={online}>
          Neither this computer nor the phone can read its format. Another program may.
        </Cannot>
      )}
      {active && shows && !online && !whole && (
        <p className="viewer-away" role="status">
          The phone is not connected. The whole picture comes once it is back.
        </p>
      )}
      {slow && real && <span className="waiting" role="status" aria-label="Loading" />}
      {active && shows && real && fit && <Zoom tools={tools} percent={Math.round((look.scale / close) * 100)} whole={isWhole} onBy={by} onWhole={() => either()} onTurn={() => turn(1)} />}
    </div>
  );
}
