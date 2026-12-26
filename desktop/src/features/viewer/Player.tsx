import { Maximize, Minimize, Music, Pause, Play, Volume1, Volume2, VolumeX } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { useSetting } from "../../core/settings";
import { clock, IconButton, useSlow } from "../../ui/kit";
import { Menu, MenuItem } from "../../ui/Menu";
import { Cannot, Lost } from "./Cannot";
import type { Shown } from "./kind";
import { fitted } from "./look";
import { doneWith, isAway, isOld, playable, reach, whyNot, type Playable } from "./phone";
import type { Stage } from "./Tools";
import { useIdle } from "./useIdle";

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];
const SKIP = 5;
/** So many seconds it may stand still before it waits, or the phone is gone for it, and before it is asked for anew. */
const STILL = 2;
const STUCK = 15;
/** A phone that is just back is given so many milliseconds. */
const SETTLES = 500;

/** How far it is, for what draws that. */
interface Now {
  time: number;
  lasts: number;
  /** Until where it is here already. */
  here: number;
  playing: boolean;
  waiting: boolean;
}

const BEFORE: Now = { time: 0, lasts: 0, here: 0, playing: false, waiting: false };

/** Ends a player, sound and all, and has the engine give back what it took. */
function end(player: HTMLMediaElement) {
  player.pause();
  player.removeAttribute("src");
  player.load();
}

function read(player: HTMLMediaElement, lasts: number | undefined): Now {
  const { currentTime: time, duration, buffered, paused, readyState, seeking } = player;
  let here = 0;
  for (let at = 0; at < buffered.length; at++) if (buffered.start(at) <= time + 0.5) here = Math.max(here, buffered.end(at));
  return { time, lasts: Number.isFinite(duration) && duration > 0 ? duration : (lasts ?? 0), here, playing: !paused, waiting: !paused && (seeking || readyState < HTMLMediaElement.HAVE_FUTURE_DATA) };
}

interface Props extends Stage {
  item: Shown;
  /** How large its small picture is, if the page behind shows it already. */
  small?: { width: number; height: number };
  sound: boolean;
  /** Whether it was opened to be played, and not come across. */
  starts: boolean;
  full: boolean;
  onFull: () => void;
}

type Problem = { gone: string } | { old: true } | { unplayable: true } | { stopped: true } | { away: true };

/** How often it is tried again from the same place. */
const TRIES = 3;

/** Plays a video or a sound from the phone, which sends the part that is played. */
export function Player({ item, small, sound, starts, peer, online, room, keys, swipe, full, onFull }: Props) {
  const stage = useRef<HTMLDivElement>(null);
  const player = useRef<HTMLVideoElement>(null);
  const [wanted, setWanted] = useState(starts);
  const [from, setFrom] = useState<Playable>();
  const [problem, setProblem] = useState<Problem>();
  const [now, setNow] = useState(BEFORE);
  const [aimed, setAimed] = useState<number>();
  const [picture, setPicture] = useState(small);
  const [covered, setCovered] = useState(true);
  const [speed, setSpeed] = useState(1);
  const [volume, setVolume] = useSetting("viewer.volume", 1);
  const [muted, setMuted] = useSetting("viewer.muted", false);
  const [asksSpeed, setAsksSpeed] = useState(false);
  const speeds = useRef<HTMLButtonElement>(null);
  const systems = useRef(true);
  /** Where it goes on once it can: after the phone was away, or where one aimed before it was ready. */
  const resume = useRef(0);
  /** Whether it is there. Until then its own time says nothing. */
  const there = useRef(false);
  const idle = useIdle(stage, now.playing && !sound && !asksSpeed);
  const slow = useSlow(wanted && !problem && (now.waiting || !from), 400);

  // An address is good until the page is done with it, and the phone sends nothing for one that nobody plays.
  const [tried, setTried] = useState(0);
  const connected = useRef(online);
  connected.current = online;
  useEffect(() => {
    if (!wanted) return;
    if (!connected.current) return setProblem({ away: true });
    let lent: Playable | undefined;
    let over = false;
    playable(item, peer).then(
      (found) => {
        if (over) return doneWith(found);
        lent = found;
        systems.current = found.systems;
        reached.current = -Infinity;
        there.current = false;
        setFrom(found);
      },
      (error: unknown) => over || setProblem(isAway(String(error)) ? { away: true } : isOld(String(error)) ? { old: true } : { gone: String(error) }),
    );
    return () => {
      over = true;
      if (lent) doneWith(lent);
      setFrom(undefined);
    };
    // Photos reads its list anew when the phone is back, which is no reason to begin anew with what plays.
  }, [item.id, peer, wanted, tried]);

  // While the phone is away it plays what is here already. If that was not enough, it goes on once the phone is back.
  const broke = problem !== undefined && "away" in problem;
  useEffect(() => {
    if (!online || !broke) return;
    const timer = setTimeout(() => {
      setProblem(undefined);
      setTried((times) => times + 1);
    }, SETTLES);
    return () => clearTimeout(timer);
  }, [online, broke]);

  const hold = useCallback((element: HTMLVideoElement | null) => {
    if (!element) return;
    player.current = element;
    return () => {
      player.current = null;
      end(element);
    };
  }, []);

  useEffect(() => {
    if (!player.current) return;
    player.current.volume = volume;
    player.current.muted = muted;
    player.current.playbackRate = speed;
  }, [volume, muted, speed, from]);

  const reached = useRef(-Infinity);
  const told = () => {
    if (!player.current || !from) return;
    const now = read(player.current, item.lasts);
    setNow(now);
    // WebKitGTK's player is at 0 once it broke.
    if (there.current && now.time > 0) resume.current = now.time;
    // Now and then, and at once after a jump.
    if (now.lasts === 0 || Math.abs(now.time - reached.current) < 5) return;
    reached.current = now.time;
    reach(from, now.time, now.lasts);
  };

  const stuck = useRef({ at: -1, times: 0 });
  /** It stops here. Says whether it did so too often in this place. */
  const stops = () => {
    if (connected.current) stuck.current = { at: resume.current, times: Math.abs(resume.current - stuck.current.at) < 1 ? stuck.current.times + 1 : 1 };
    return stuck.current.times > TRIES;
  };
  const failed = async () => {
    const { error } = player.current!;
    if (stops()) return setProblem({ stopped: true });
    // One that broke off is asked for again when the phone is back. Until then the last picture stays.
    const reason = connected.current ? await whyNot(item, peer) : undefined;
    if (!connected.current || error?.code === MediaError.MEDIA_ERR_NETWORK || (reason && isAway(reason))) setProblem({ away: true });
    else setProblem(reason ? { gone: reason } : { unplayable: true });
  };

  // WebKitGTK's player says nothing when it has played all that came, and stands still.
  useEffect(() => {
    if (!from || problem) return;
    let seen = "";
    let still = 0;
    const timer = setInterval(() => {
      const element = player.current;
      if (!element || element.paused || element.ended) return void (still = 0);
      const { time, here } = read(element, item.lasts);
      still = seen === `${time} ${here}` ? still + 1 : 0;
      seen = `${time} ${here}`;
      if (still < STILL) return;
      setNow((now) => ({ ...now, waiting: true }));
      if (connected.current && still < STUCK) return;
      if (stops()) setProblem({ stopped: true });
      else if (connected.current) setTried((times) => times + 1);
      else setProblem({ away: true });
    }, 1000);
    return () => clearInterval(timer);
  }, [from, problem]);

  // It asks for one place at a time: the phone starts anew for each.
  const next = useRef<number>(undefined);
  const seek = (time: number) => {
    const to = Math.min(Math.max(0, time), Math.max(0, now.lasts - 0.1));
    resume.current = to;
    there.current = false;
    setAimed(to);
    if (!player.current || player.current.readyState === 0) return;
    if (player.current.seeking) next.current = to;
    else player.current.currentTime = to;
  };
  const arrived = () => {
    if (next.current !== undefined && player.current) {
      player.current.currentTime = next.current;
      next.current = undefined;
    } else {
      there.current = true;
      setAimed(undefined);
    }
    told();
  };

  const toggle = () => {
    if (!wanted) return setWanted(true);
    const element = player.current;
    if (!element) return;
    if (element.ended) element.currentTime = 0;
    if (element.paused) element.play().catch(() => {});
    else element.pause();
  };
  const louder = (by: number) => {
    setMuted(false);
    setVolume(Math.min(1, Math.max(0, Math.round((volume + by) * 20) / 20)));
  };
  const faster = (by: 1 | -1) => setSpeed((speed) => SPEEDS[Math.min(SPEEDS.length - 1, Math.max(0, SPEEDS.indexOf(speed) + by))]);
  const time = aimed ?? (now.time || resume.current);

  useEffect(() => {
    const mine = ({ key, shiftKey, target }: KeyboardEvent) => {
      const slides = (target as HTMLInputElement).type === "range";
      if (key === " " || key.toLowerCase() === "k") toggle();
      else if (key.toLowerCase() === "j" || (shiftKey && key === "ArrowLeft")) seek(time - SKIP * (shiftKey ? 1 : 2));
      else if (key.toLowerCase() === "l" || (shiftKey && key === "ArrowRight")) seek(time + SKIP * (shiftKey ? 1 : 2));
      else if (key === "ArrowUp" && !slides) louder(0.05);
      else if (key === "ArrowDown" && !slides) louder(-0.05);
      else if (key.toLowerCase() === "m") setMuted(!muted);
      else if (key === ">") faster(1);
      else if (key === "<") faster(-1);
      else return false;
      return true;
    };
    keys.current = mine;
    return () => {
      if (keys.current === mine) keys.current = null;
    };
  });

  useEffect(() => {
    const element = stage.current!;
    element.addEventListener("wheel", swipe, { passive: true });
    return () => element.removeEventListener("wheel", swipe);
  }, [swipe]);

  const shape = picture ?? { width: 16, height: 9 };
  // A small video is as large as the window lets it be, as in any player.
  const fit = fitted({ width: shape.width * 1000, height: shape.height * 1000 }, room);
  const lost = problem && "gone" in problem;
  const unplayable = problem && ("unplayable" in problem || "old" in problem || "stopped" in problem);
  const away = broke || (!online && !wanted);
  const VolumeIcon = muted || volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;

  return (
    <div ref={stage} className="player" data-idle={idle} data-sound={sound}>
      {!lost && !unplayable && (
        <div data-place={sound ? undefined : ""} className={sound ? "player-sound" : "player-video"} style={sound ? undefined : { width: fit.width, height: fit.height }} onClick={sound ? undefined : toggle} onDoubleClick={sound ? undefined : onFull}>
          {from && (
            <video
              key={tried}
              ref={hold}
              src={from.address}
              autoPlay
              playsInline
              hidden={sound}
              aria-label={item.name}
              onLoadedMetadata={({ currentTarget: element }) => {
                if (!sound) {
                  // It has a picture that nothing here can read: its sound alone would only confuse.
                  if (element.videoWidth === 0) return setProblem({ unplayable: true });
                  setPicture({ width: element.videoWidth, height: element.videoHeight });
                }
                element.playbackRate = speed;
                there.current = resume.current === 0;
                if (!there.current) element.currentTime = resume.current;
                told();
              }}
              onLoadedData={() => setCovered(false)}
              onTimeUpdate={told}
              onProgress={told}
              onDurationChange={told}
              onPlay={told}
              onPlaying={told}
              onPause={told}
              onWaiting={told}
              onSeeking={told}
              onSeeked={arrived}
              onEnded={told}
              onError={() => void failed()}
            />
          )}
          {!sound && covered && item.small && <img src={item.small} alt="" decoding="sync" draggable={false} onLoad={({ currentTarget: { naturalWidth: width, naturalHeight: height } }) => setPicture((known) => known ?? { width, height })} />}
          {sound && (
            <>
              <span className="player-cover">
                <Music size={40} />
                {item.small && <img src={item.small} alt="" onError={({ currentTarget }) => (currentTarget.hidden = true)} />}
              </span>
              <h2>{item.name}</h2>
            </>
          )}
          {!wanted && !sound && (
            <button type="button" className="player-start" aria-label={`Play ${item.name}`} onClick={(event) => (event.stopPropagation(), toggle())}>
              <Play size={30} fill="currentColor" />
            </button>
          )}
          {slow && !away && <span className="waiting" role="status" aria-label="Loading" />}
        </div>
      )}
      {lost && <Lost item={item} why={problem.gone} online={online} />}
      {unplayable && (
        <Cannot item={item} title={`This ${sound ? "sound" : "video"} ${"stopped" in problem ? "stopped" : "does not play here"}`} online={online}>
          {"old" in problem
            ? "Orither on the phone is too old to send it while it plays. Update it in Settings, or open it another way."
            : "stopped" in problem
              ? "The rest of it did not come. See whether this computer still has room on its disk."
              : systems.current
                ? "This computer cannot play its format yet. Another program may, and Orither will too once your system can."
                : "Orither cannot read its format. Another program, such as VLC, may play it."}
        </Cannot>
      )}
      {!lost && !unplayable && away && (
        <p className="viewer-away" role="status">
          The phone is not connected. {wanted ? "It goes on from here once the phone is back." : "It plays once the phone is back."}
        </p>
      )}
      {!lost && !unplayable && (
        <div className="player-bar" role="group" aria-label="Player">
          <IconButton icon={now.playing && !away ? Pause : Play} label={now.playing && !away ? "Pause (K)" : "Play (K)"} onClick={toggle} />
          <span className="num">{clock(time)}</span>
          <input
            className="player-line"
            type="range"
            min={0}
            max={now.lasts || item.lasts || 0}
            step={0.1}
            value={time}
            disabled={!now.lasts && !item.lasts}
            aria-label="Position"
            aria-valuetext={`${clock(time)} of ${clock(now.lasts || item.lasts || 0)}`}
            style={{ ["--at" as string]: share(time, now.lasts), ["--here" as string]: share(now.here, now.lasts) }}
            onChange={({ currentTarget }) => seek(Number(currentTarget.value))}
          />
          <span className="num dim">{clock(now.lasts || item.lasts || 0)}</span>
          <span className="player-volume">
            <IconButton icon={VolumeIcon} label={muted ? "Sound on (M)" : "Sound off (M)"} onClick={() => setMuted(!muted)} />
            <input
              className="player-line"
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={muted ? 0 : volume}
              aria-label="Volume"
              aria-valuetext={`${Math.round((muted ? 0 : volume) * 100)} percent`}
              style={{ ["--at" as string]: muted ? 0 : volume, ["--here" as string]: 0 }}
              onChange={({ currentTarget }) => (setMuted(false), setVolume(Number(currentTarget.value)))}
            />
          </span>
          <button ref={speeds} type="button" className="viewer-percent num" aria-haspopup="menu" aria-expanded={asksSpeed} aria-label={`Speed: ${speed} times`} title="Speed (< and >)" onClick={() => setAsksSpeed(!asksSpeed)}>
            {speed}×
          </button>
          <Menu open={asksSpeed} onClose={() => setAsksSpeed(false)} anchor={speeds} align="end" label="Speed">
            {SPEEDS.map((one) => (
              <MenuItem key={one} checked={one === speed} onPick={() => (setSpeed(one), setAsksSpeed(false))}>
                {one === 1 ? "Normal" : `${one}×`}
              </MenuItem>
            ))}
          </Menu>
          {!sound && <IconButton icon={full ? Minimize : Maximize} label={full ? "Leave full screen (F)" : "Full screen (F)"} onClick={onFull} />}
        </div>
      )}
    </div>
  );
}

const share = (part: number, whole: number) => (whole > 0 ? Math.min(1, part / whole) : 0);
