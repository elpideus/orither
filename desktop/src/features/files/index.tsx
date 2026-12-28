import { ArrowDown, ArrowUp, ChevronRight, Download, ExternalLink, FolderOpen, LayoutGrid, List, type LucideIcon, Maximize2, Rows3, Send, Trash2, TriangleAlert } from "lucide-react";
import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import type { Feature } from "../../core/feature";
import { announce } from "../../core/island";
import { call, focusedId, useCall, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { useSetting } from "../../core/settings";
import { OffPage, useOff } from "../../ui/Access";
import { placeEntries } from "../../ui/anywhere";
import { Back } from "../../ui/Back";
import { Button, bytes, Empty, IconButton, Loaded, Notice, PageHead, when } from "../../ui/kit";
import { moveFocus, openMenu } from "../../ui/Menu";
import { AskDelete } from "../collection/AskDelete";
import { CollectionBones } from "../collection/Bones";
import { Collection, type Hold } from "../collection/Collection";
import { NONE, only, type Picked, still, toggled } from "../collection/selection";
import { SelectionBar } from "../collection/SelectionBar";
import { carry } from "../drag/carry";
import { useLanded } from "../drag/places";
import type { Shown } from "../viewer/kind";
import { download, openElsewhere } from "../viewer/phone";
import { Viewer } from "../viewer/Viewer";
import { sendFiles, type Root } from "./send";
import { arranged, type Entry, type Order } from "./sort";
import { type Row, shapeOf, small, TILE_BONES, TILES, type View } from "./Tiles";
import "./files.css";

const shown = (entry: Entry): Shown => ({
  id: entry.path,
  name: entry.name,
  mime: entry.mime,
  size: entry.size,
  date: entry.modified,
  phone: focusedId(),
  source: { feature: "files", method: "read", body: { path: entry.path } },
  small: small(entry),
});

const COLUMNS: { by: Order["by"]; title: string }[] = [
  { by: "name", title: "Name" },
  { by: "size", title: "Size" },
  { by: "modified", title: "Changed" },
  { by: "kind", title: "Kind" },
];

const VIEWS: { view: View; label: string; icon: LucideIcon }[] = [
  { view: "grid", label: "Pictures", icon: LayoutGrid },
  { view: "list", label: "List", icon: List },
  { view: "details", label: "Details", icon: Rows3 },
];

/** The folder shown last. Going up from it, it is where the keyboard goes on. */
let last = "";
const below = (path: string) => (last.startsWith(`${path}/`) ? `${path}/${last.slice(path.length + 1).split("/")[0]}` : undefined);

/** How the person looks at files: the same in every folder. */
const useView = () => useSetting<View>("files.view", "details");
const useSize = () => useSetting("files.size", 132);
const useOrder = () => useSetting<Order>("files.order", { by: "name", down: false });

interface HeadProps {
  /** Not known yet, where the storage is still asked for. */
  root?: Root;
  /** The folder, by its names from the top. */
  relative: string[];
  away: boolean;
  onEnter?: (path: string) => void;
  onSend?: () => void;
}

const crumbsOf = (root: string, relative: string[]) => [{ name: "Files", path: root }, ...relative.map((name, index) => ({ name, path: `${root}/${relative.slice(0, index + 1).join("/")}` }))];

function Head({ root, relative, away, onEnter, onSend }: HeadProps) {
  const [view, setView] = useView();
  const [size, setSize] = useSize();
  const crumbs = crumbsOf(root?.path ?? "", relative);
  return (
    <header className="page-head">
      <Back />
      <h1 className="unseen">Files</h1>
      <nav className="files-crumbs" aria-label="Folder">
        {crumbs.map((crumb, index) => (
          <span key={crumb.path}>
            {index > 0 && <ChevronRight size={14} className="dim" />}
            <button type="button" {...(root && { "data-drop": crumb.path, "data-drop-name": crumb.name })} aria-current={index === crumbs.length - 1 ? "location" : undefined} onClick={() => onEnter?.(crumb.path)}>
              {crumb.name}
            </button>
          </span>
        ))}
      </nav>
      <span className="spacer" />
      {root && <span className="dim num">{bytes(root.free)} free</span>}
      {view === "grid" && <input className="slider" type="range" min={96} max={256} step={4} value={size} aria-label="Size of the pictures" onChange={(event) => setSize(Number(event.target.value))} />}
      <span className="files-views" role="radiogroup" aria-label="How files are shown" onKeyDown={(event) => moveFocus(event, { next: ["ArrowRight"], back: ["ArrowLeft"] })}>
        {VIEWS.map(({ view: one, label, icon }) => (
          <IconButton key={one} icon={icon} label={label} role="radio" aria-checked={one === view} active={one === view} onClick={() => setView(one)} />
        ))}
      </span>
      <Button onClick={onSend} disabled={away || !root}>
        <Send size={15} />
        Send files
      </Button>
    </header>
  );
}

/** What a folder's files are sorted by, over the files or what stands in for them. */
function Folder({ children, ...place }: { children: ReactNode; "data-away"?: boolean; "data-drop"?: string; "data-drop-name"?: string }) {
  const [order, setOrder] = useOrder();
  const [view] = useView();
  return (
    <div className="files" {...place}>
      <div className="files-row files-head" data-view={view}>
        {COLUMNS.map(({ by, title }) => (
          <button key={by} type="button" aria-pressed={order.by === by} onClick={() => setOrder({ by, down: order.by === by ? !order.down : by !== "name" })}>
            {title}
            {order.by === by && (order.down ? <ArrowDown size={13} /> : <ArrowUp size={13} />)}
          </button>
        ))}
      </div>
      {children}
    </div>
  );
}

function FolderBones() {
  const [view] = useView();
  const [size] = useSize();
  const shape = useMemo(() => shapeOf(view, size), [view, size]);
  return (
    <Folder>
      <CollectionBones shape={shape}>{TILE_BONES[view]}</CollectionBones>
    </Folder>
  );
}

/** The page for one folder, by its names from the top. */
function Browser({ root, relative }: { root: Root; relative: string[] }) {
  const phone = usePhone();
  const { go } = useNav();
  const path = [root.path, ...relative].join("/");
  const listing = useCall<Entry[]>("files", "list", { path });
  const [order] = useOrder();
  const [view] = useView();
  const [size] = useSize();
  const [picked, setPicked] = useState<Picked>(() => ({ ...NONE, from: below(path), at: below(path) }));
  const [asking, setAsking] = useState<{ open: boolean; some: Row[] }>({ open: false, some: [] });
  const [open, setOpen] = useState<string>();
  const list = useRef<Hold>(null);
  const shape = useMemo(() => shapeOf(view, size), [view, size]);
  const entries = useMemo<Row[]>(() => arranged(listing.data ?? [], order).map((entry) => ({ ...entry, id: entry.path })), [listing.data, order]);
  const all = useMemo(() => entries.filter(({ folder }) => !folder).map(shown), [entries]);
  const chosen = entries.filter(({ id }) => picked.ids.has(id));
  const crumbs = crumbsOf(root.path, relative);
  const away = listing.away;
  useEffect(() => void (last = path), [path]);
  useEffect(() => {
    if (listing.data) setPicked((picked) => still(picked, new Set(entries.map(({ id }) => id))));
  }, [entries]);

  const enter = (folder: string) => go(["files", ...folder.slice(root.path.length).split("/").filter(Boolean)].join("/"));
  const enterOrShow = ({ folder, path }: Row) => (folder ? enter(path) : setOpen(path));
  const save = (some: Row[]) => download(some.filter(({ folder }) => !folder).map(shown));
  /** What saving them is called: folders stay on the phone, and that is said before it is done. */
  const saving = (some: Row[]) => {
    const files = some.filter(({ folder }) => !folder).length;
    const folders = some.length - files;
    if (folders > 0) return `Download ${files} ${files === 1 ? "file" : "files"}, not the ${folders === 1 ? "folder" : "folders"}`;
    return files > 1 ? `Download ${files}` : "Download";
  };

  const take = (item: Row, press: PointerEvent, begins: () => void) => {
    const some = picked.ids.has(item.id) ? chosen : [item];
    carry(
      press,
      () => ({ first: { ...item, picture: small(item) }, files: some.filter(({ folder }) => !folder).map(shown), paths: some.map(({ path }) => path), count: some.length }),
      () => {
        begins();
        if (some[0] === item && some.length === 1) setPicked(only(item.id));
      },
    );
  };
  useLanded(listing.reload);

  const { some: doomed } = asking;
  const keep = () => setAsking({ open: false, some: doomed });
  const remove = async () => {
    keep();
    for (const entry of doomed) {
      await call("files", "delete", { path: entry.path }, phone?.id).catch((error: unknown) =>
        announce({ id: "files-delete", icon: TriangleAlert, title: `${entry.name} was not deleted`, detail: String(error), tone: "problem", lasts: 8_000 }),
      );
    }
    // One that was looked at may not be among those selected, and they stay so.
    if (open === undefined) setPicked(NONE);
    listing.reload();
  };

  const keys = (event: KeyboardEvent) => {
    if (event.key === "Backspace" && crumbs.length > 1) enter(crumbs.at(-2)!.path);
    else if (event.key === "Delete" && chosen.length && !away) setAsking({ open: true, some: chosen });
    else return false;
    return true;
  };

  const menu = (where: MouseEvent | Element, item?: Row) => {
    if (!item) return openMenu(where, "Files", placeEntries());
    const some = picked.ids.has(item.id) ? chosen : [item];
    const files = some.filter(({ folder }) => !folder);
    openMenu(where, item.name, [
      some.length === 1 && { icon: item.folder ? FolderOpen : Maximize2, label: "Open", keys: "Enter", run: () => enterOrShow(item) },
      some.length === 1 && !item.folder && { icon: ExternalLink, label: "Open in another program", disabled: away, run: () => openElsewhere(shown(item)) },
      files.length > 0 && { icon: Download, label: saving(some), disabled: away, run: () => save(files) },
      "line",
      { icon: Trash2, label: some.length > 1 ? `Delete ${some.length}` : "Delete", keys: "Delete", danger: true, disabled: away, run: () => setAsking({ open: true, some }) },
    ]);
  };

  const what = doomed.length === 1 ? doomed[0].name : `${doomed.length} items`;
  return (
    <>
      <Head root={root} relative={relative} away={away} onEnter={enter} onSend={() => void sendFiles(path).then((sent) => sent && listing.reload(), () => {})} />
      {away && (
        <Notice>
          {phone?.device.name} is not connected. {listing.at ? `This folder is as it was at ${when(listing.at)}.` : ""}
        </Notice>
      )}
      <Loaded remote={listing} skeleton={<FolderBones />}>
        {() => (
          <Folder data-away={away} data-drop={path} data-drop-name={crumbs.at(-1)!.name}>
            <div className="collected shown">
              <Collection ref={list} label="Files" items={entries} shape={shape} Tile={TILES[view]} picked={picked} onPick={setPicked} onOpen={enterOrShow} onMenu={menu} onCarry={away ? undefined : take} onKey={keys} empty={<Empty title="This folder is empty" />} />
              <SelectionBar count={chosen.length} size={chosen.some(({ folder }) => folder) ? undefined : chosen.reduce((sum, { size }) => sum + size, 0)} onClear={() => setPicked(NONE)}>
                {chosen.some(({ folder }) => !folder) && (
                  <Button onClick={() => save(chosen)} disabled={away}>
                    <Download size={15} />
                    {chosen.some(({ folder }) => folder) ? saving(chosen) : "Download"}
                  </Button>
                )}
                <Button onClick={() => setAsking({ open: true, some: chosen })} disabled={away}>
                  <Trash2 size={15} />
                  Delete
                </Button>
              </SelectionBar>
            </div>
          </Folder>
        )}
      </Loaded>
      {open !== undefined && (
        <Viewer
          items={all}
          id={open}
          peer={phone?.id}
          tileOf={({ id }) => list.current?.tileOf(id)?.querySelector(".files-picture:not([data-plain])") ?? null}
          selection={{ count: picked.ids.size > 1 ? picked.ids.size : 0, has: ({ id }) => picked.ids.has(id), toggle: ({ id }) => setPicked(toggled(picked, id)) }}
          onMove={(id) => {
            setOpen(id);
            setPicked(picked.ids.size > 1 ? { ...picked, from: id, at: id } : only(id));
            list.current?.reveal(id);
          }}
          onDelete={({ id }) => setAsking({ open: true, some: entries.filter((entry) => entry.id === id) })}
          onClose={() => setOpen(undefined)}
        />
      )}
      <AskDelete open={asking.open} what={what} onKeep={keep} onDelete={() => void remove()}>
        {doomed.some(({ folder }) => folder) && " A folder that still has something in it stays."}
      </AskDelete>
    </>
  );
}

function Page() {
  const { rest, go } = useNav();
  const phone = usePhone()?.id;
  const shownOf = useRef(phone);
  const roots = useCall<Root[]>("files", "roots");
  const relative = rest.split("/").filter(Boolean);
  const bones = (
    <>
      <Head relative={relative} away={false} />
      <FolderBones />
    </>
  );
  const off = useOff("files");
  // Another phone has other folders.
  useEffect(() => {
    if (phone !== shownOf.current && rest) go("files", true);
    shownOf.current = phone;
  }, [phone]);
  return (
    <div className="page">
      {off ? (
        <>
          <PageHead title="Files" />
          <OffPage access={off} />
        </>
      ) : (
        <Loaded remote={roots} title="Files" skeleton={bones}>{(data) => (data[0] ? <Browser key={`${phone}/${rest}`} root={data[0]} relative={relative} /> : <Empty title="No storage found on this phone" />)}</Loaded>
      )}
    </div>
  );
}

export const files: Feature = { id: "files", title: "Files", icon: FolderOpen, Page, tab: true };
