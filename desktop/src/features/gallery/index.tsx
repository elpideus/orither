import { Check, CheckCheck, Circle, CircleCheck, Download, ExternalLink, ImageOff, Images, Maximize2, Play, Trash2, X } from "lucide-react";
import { type KeyboardEvent, type MouseEvent, useEffect, useMemo, useRef, useState } from "react";

import type { Feature } from "../../core/feature";
import { call, focusedId, media, useCall, useNotice, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { useSetting } from "../../core/settings";
import { OffPage, useOff } from "../../ui/Access";
import { placeEntries } from "../../ui/anywhere";
import { Button, clock, Empty, Loaded, Notice, PageHead, Select } from "../../ui/kit";
import { openMenu } from "../../ui/Menu";
import { late } from "../../ui/late";
import { Bone } from "../../ui/Skeleton";
import { useBroken } from "../../ui/useBroken";
import { CollectionBones } from "../collection/Bones";
import { Collection, type Hold, rem, type TileProps } from "../collection/Collection";
import type { Shape } from "../collection/layout";
import { everything, NONE, still, toggled } from "../collection/selection";
import { SelectionBar } from "../collection/SelectionBar";
import { carry } from "../drag/carry";
import { photosPlace, useLanded } from "../drag/places";
import type { Shown } from "../viewer/kind";
import { download, openElsewhere } from "../viewer/phone";
import { Viewer } from "../viewer/Viewer";
import { type Album, calledAmong } from "./albums";
import { useRemoval } from "./remove";
import "./gallery.css";

interface Item {
  id: string;
  name: string;
  date: number;
  video: boolean;
  /** Not told by a phone with an older Orither, like what follows. */
  size?: number;
  mime?: string | null;
  /** In milliseconds. */
  lasts?: number | null;
}

/** The first ones are there soon, and the rest follows, so that one can scroll to any day and select all. */
const FIRST = 120;
const THEN = 2_000;
const THUMBNAIL = 360;
/** The phone lists a new picture only once it has looked at it, which takes it a moment. */
const SEEN_AFTER = 1_500;
const month = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric" });
const count = new Intl.NumberFormat();

const thumbnail = (item: Item) => media.url("gallery", "thumbnail", { id: item.id, size: THUMBNAIL });

/** All of an album on a phone, the newest first. `asked` changes when the page was asked to look again. */
function useItems(phone: string | undefined, album: string | undefined, online: boolean, asked: unknown) {
  const [items, setItems] = useState<Item[]>([]);
  const [problem, setProblem] = useState<string>();
  const [tried, setTried] = useState(0);
  const [heard, setHeard] = useState(false);

  useEffect(() => {
    if (!online) return;
    let here = true;
    const load = async () => {
      const all = new Map<string, Item>();
      for (let offset = 0, limit = FIRST; here; offset += limit, limit = THEN) {
        const next = await call<Item[]>("gallery", "items", { album, offset, limit }, phone);
        for (const item of next) all.set(item.id, item);
        if (here) setHeard(true);
        const whole = next.length < limit;
        // What was there already stays until all of it was looked at anew.
        if (here) setItems((known) => (whole || all.size > known.length ? [...all.values()] : known));
        if (whole) return;
      }
    };
    setProblem(undefined);
    load().catch((error: unknown) => here && setProblem(String(error)));
    return () => void (here = false);
  }, [phone, album, online, asked, tried]);

  return { items, loading: online && !heard && !problem, problem, again: () => setTried((times) => times + 1) };
}

/** The months they are from, in their order. */
function months(items: Item[]) {
  const found: { name: string; count: number; at: number }[] = [];
  for (const { date } of items) {
    const day = new Date(date);
    const at = day.getFullYear() * 12 + day.getMonth();
    if (found.at(-1)?.at === at) found.at(-1)!.count++;
    else found.push({ name: month.format(day), count: 1, at });
  }
  return found;
}

/** How the photos lie, whether they are there or not. */
const useShape = (size: number) => useMemo<Shape>(() => ({ least: size, height: (width) => width, gap: 4, heading: 2.25 * rem(), after: 16 }), [size]);

const PhotoBones = ({ size }: { size: number }) => <CollectionBones shape={useShape(size)}>{() => <Bone className="photo-picture" />}</CollectionBones>;

const shown = (item: Item): Shown => ({
  id: item.id,
  name: item.name,
  mime: item.mime ?? (item.video ? "video/*" : "image/*"),
  size: item.size,
  date: item.date,
  lasts: item.lasts ? item.lasts / 1000 : undefined,
  phone: focusedId(),
  source: { feature: "gallery", method: "original", body: { id: item.id } },
  small: thumbnail(item),
});

function Tile({ item, picked }: TileProps<Item>) {
  const [broken, failed] = useBroken();
  return (
    <div className="photo" data-picked={picked} data-grip>
      <div className="photo-picture">{broken ? <ImageOff size={20} /> : <img src={thumbnail(item)} alt="" loading="lazy" decoding="async" draggable={false} onError={failed} {...late} />}</div>
      {item.video && (
        <span className="photo-video num">
          {item.lasts ? clock(item.lasts / 1000) : ""}
          <Play size={13} fill="currentColor" />
        </span>
      )}
      <span className="photo-pick" data-check title={picked ? "Unselect" : "Select"}>
        <Check size={13} strokeWidth={3} />
      </span>
    </div>
  );
}

function Grid({ album, size, asked }: { album: string | undefined; size: number; asked: unknown }) {
  const phone = usePhone();
  const online = phone?.online ?? false;
  const { items, loading, problem, again } = useItems(phone?.id, album, online, asked);
  const [picked, setPicked] = useState(NONE);
  const [open, setOpen] = useState<string>();
  const list = useRef<Hold>(null);
  const all = useMemo(() => items.map(shown), [items]);
  const groups = useMemo(() => months(items), [items]);
  const shape = useShape(size);
  useEffect(() => setPicked((picked) => still(picked, new Set(items.map(({ id }) => id)))), [items]);

  const chosen = all.filter(({ id }) => picked.ids.has(id));
  const removal = useRemoval();
  const keys = ({ key }: KeyboardEvent) => {
    if (key !== "Delete" || chosen.length === 0 || !online) return false;
    removal.ask(chosen);
    return true;
  };
  const sizes = chosen.map((item) => item.size);
  const menu = (where: MouseEvent | Element, item?: Item) => {
    const several = item && picked.ids.has(item.id) && picked.ids.size > 1;
    const what = !item ? [] : several ? chosen : [shown(item)];
    if (!item) return openMenu(where, "Photos", [{ icon: CheckCheck, label: "Select all", keys: "Ctrl+A", disabled: items.length === 0, run: () => setPicked(everything(picked, items.map(({ id }) => id))) }, "line", ...placeEntries()]);
    const selected = picked.ids.has(item.id);
    openMenu(where, item.name, [
      { icon: Maximize2, label: "Open", keys: "Enter", run: () => setOpen(item.id) },
      !several && { icon: ExternalLink, label: "Open in another program", disabled: !online, run: () => openElsewhere(what[0]) },
      { icon: Download, label: several ? `Download ${what.length}` : "Download", disabled: !online, run: () => download(what) },
      "line",
      { icon: selected ? CircleCheck : Circle, label: selected ? "Unselect" : "Select", keys: "Space", run: () => setPicked(toggled(picked, item.id)) },
      picked.ids.size > 0 && { icon: X, label: "Select nothing", keys: "Esc", run: () => setPicked(NONE) },
      "line",
      { icon: Trash2, label: several ? `Delete ${what.length}` : "Delete", keys: selected ? "Delete" : undefined, danger: true, disabled: !online, run: () => removal.ask(what) },
    ]);
  };

  const take = (item: Item, press: PointerEvent, begins: () => void) => {
    const files = picked.ids.has(item.id) ? chosen : [shown(item)];
    carry(press, () => ({ first: { name: item.name, picture: thumbnail(item), folder: false }, files, paths: [], count: files.length }), begins);
  };

  if (loading) return <PhotoBones size={size} />;
  return (
    <div className="collected" {...photosPlace}>
      <Collection ref={list} label="Photos" items={items} groups={groups} shape={shape} Tile={Tile} picked={picked} onPick={setPicked} quick onOpen={({ id }) => setOpen(id)} onMenu={menu} onCarry={online ? take : undefined} onKey={keys} />
      {problem && (
        <p className="photos-problem">
          {items.length > 0 ? "The rest of the photos" : "The photos"} did not load. {problem}
          <Button onClick={again}>Try again</Button>
        </p>
      )}
      <SelectionBar count={chosen.length} size={sizes.reduce<number | undefined>((sum, size) => (sum === undefined || size === undefined ? undefined : sum + size), 0)} onClear={() => setPicked(NONE)}>
        <Button disabled={!online} onClick={() => download(chosen)}>
          <Download size={15} />
          Download
        </Button>
        <Button disabled={!online} onClick={() => removal.ask(chosen)}>
          <Trash2 size={15} />
          Delete
        </Button>
      </SelectionBar>
      {removal.question}
      {open !== undefined && (
        <Viewer
          items={all}
          id={open}
          peer={phone?.id}
          tileOf={({ id }) => list.current?.tileOf(id)?.querySelector(".photo-picture") ?? null}
          selection={{ count: picked.ids.size, has: ({ id }) => picked.ids.has(id), toggle: ({ id }) => setPicked(toggled(picked, id)) }}
          onMove={(id) => {
            setOpen(id);
            setPicked({ ...picked, from: id, at: id });
            list.current?.reveal(id);
          }}
          onDelete={(photo) => removal.ask([photo])}
          onClose={() => setOpen(undefined)}
        />
      )}
    </div>
  );
}

const ALL = "all";

function Page() {
  const phone = usePhone();
  const albums = useCall<Album[]>("gallery", "albums");
  const off = useOff("photos");
  const { rest: picked, go } = useNav();
  const [size, setSize] = useSetting("photos.size", 128);
  const data = albums.data ?? [];
  const loading = albums.data === undefined && !albums.away && !albums.error && !off;
  const called = calledAmong(data);
  // An album goes with its last photo.
  const album = data.some(({ id }) => id === picked) ? picked : ALL;
  useNotice("gallery", "changed", albums.reload);
  useLanded(() => setTimeout(albums.reload, SEEN_AFTER));
  return (
    <div className="page">
      <PageHead title="Photos">
        {(data.length > 0 || loading) && (
          <>
            <input className="slider" type="range" min={88} max={240} step={4} value={size} aria-label="Size of the pictures" onChange={(event) => setSize(Number(event.target.value))} />
            <Select label="Album" disabled={loading} value={album} options={[{ value: ALL, label: "All photos" }, ...data.map((one) => ({ value: one.id, label: `${called(one)} (${count.format(one.count)})` }))]} onChange={(id) => go(id === ALL ? "gallery" : `gallery/${id}`, true)} />
          </>
        )}
      </PageHead>
      {albums.away && albums.data && <Notice>{phone?.device.name} is not connected. Pictures you have not looked at yet show once it is back.</Notice>}
      {off ? (
        <OffPage access={off} />
      ) : (
        <Loaded remote={albums} skeleton={<PhotoBones size={size} />}>
          {() => (data.length === 0 ? <Empty title="No photos or videos on this phone" /> : <Grid key={`${phone?.id}/${album}`} album={album === ALL ? undefined : album} size={size} asked={albums.at} />)}
        </Loaded>
      )}
    </div>
  );
}

export const gallery: Feature = { id: "gallery", title: "Photos", icon: Images, Page, tab: true };
