import { File, FileArchive, FileAudio, FileImage, FileText, FileVideo, Folder, type LucideIcon, Play, Smartphone } from "lucide-react";
import type { PointerEvent, ReactNode } from "react";

import { media } from "../../core/link";
import { bytes, when } from "../../ui/kit";
import { late } from "../../ui/late";
import { Bone, uneven, Words } from "../../ui/Skeleton";
import { useBroken } from "../../ui/useBroken";
import { rem, type TileProps } from "../collection/Collection";
import type { Shape } from "../collection/layout";
import { kindOf } from "../viewer/kind";
import { kindName } from "./kinds";
import type { Entry } from "./sort";

export type Row = Entry & { id: string };

/** How a folder is shown. */
export type View = "grid" | "list" | "details";

const ICONS: Record<string, LucideIcon> = { Folder, App: Smartphone, Archive: FileArchive, PDF: FileText, Text: FileText, Picture: FileImage, Video: FileVideo, Sound: FileAudio };

function Icon({ item, size }: { item: Row; size: number }) {
  const One = ICONS[kindName(item)] ?? File;
  return <One data-grip size={size} strokeWidth={size > 24 ? 1.25 : undefined} data-folder={item.folder} />;
}

const THUMBNAIL = 256;

/** Where its small picture is, if it has one. The day it was changed is what tells a kept one from what it is now. */
export const small = ({ path, name, mime, modified }: Entry) => (["picture", "video", "sound"].includes(kindOf({ name, mime })) ? media.url("files", "thumbnail", { path, size: THUMBNAIL, modified }) : undefined);

/** A folder takes what is let go of over it. */
const place = ({ folder, path, name }: Row) => (folder ? { "data-drop": path, "data-drop-name": name } : {});

/** The whole name in a tip, where it is cut off. */
const whole = (name: string) => ({
  onPointerEnter: ({ currentTarget: it }: PointerEvent<HTMLElement>) => {
    it.title = it.scrollWidth > it.clientWidth || it.scrollHeight > it.clientHeight + 1 ? name : "";
  },
});

const Name = ({ item, size = 18 }: { item: Row; size?: number }) => (
  <span className="files-name">
    <Icon item={item} size={size} />
    <span data-grip {...whole(item.name)}>
      {item.name}
    </span>
  </span>
);

const Details = ({ item, picked }: TileProps<Row>) => (
  <div className="files-row" data-picked={picked} {...place(item)}>
    <Name item={item} />
    <span className="dim num">{item.folder ? "" : bytes(item.size)}</span>
    <span className="dim num">{when(item.modified)}</span>
    <span className="dim">{kindName(item)}</span>
  </div>
);

const Line = ({ item, picked }: TileProps<Row>) => (
  <div className="files-line" data-picked={picked} data-grip {...place(item)}>
    <Name item={item} />
  </div>
);

function Card({ item, picked }: TileProps<Row>) {
  const [broken, failed] = useBroken();
  const picture = broken || item.folder ? undefined : small(item);
  return (
    <div className="files-card" data-picked={picked} data-grip {...place(item)}>
      <span className="files-picture" data-plain={!picture || undefined}>
        {picture ? <img src={picture} alt="" loading="lazy" decoding="async" draggable={false} onError={failed} {...late} /> : <Icon item={item} size={48} />}
        {picture && kindOf(item) === "video" && <Play size={15} fill="currentColor" />}
      </span>
      <span className="files-card-name" {...whole(item.name)}>
        {item.name}
      </span>
    </div>
  );
}

export const TILES = { grid: Card, list: Line, details: Details };

const NameBones = ({ at }: { at: number }) => (
  <span className="files-name">
    <Bone width={18} style={{ borderRadius: 4 }} />
    <span>
      <Words wide={`${uneven(at, 6, 17)}rem`} />
    </span>
  </span>
);

/** The same before it is known what they are, by their place in the list. */
export const TILE_BONES: Record<View, (at: number) => ReactNode> = {
  grid: (at) => (
    <div className="files-card">
      <span className="files-picture">
        <Bone width="76%" height="88%" style={{ borderRadius: 4 }} />
      </span>
      <span className="files-card-name">
        <Words wide={uneven(at, 46, 86)} />
      </span>
    </div>
  ),
  list: (at) => (
    <div className="files-line">
      <NameBones at={at} />
    </div>
  ),
  details: (at) => (
    <div className="files-row">
      <NameBones at={at} />
      <span>
        <Words wide="3.25rem" />
      </span>
      <span>
        <Words wide="3.25rem" />
      </span>
      <span>
        <Words wide={`${uneven(at, 2.5, 4.5)}rem`} />
      </span>
    </div>
  ),
};

/** The room of each. A card is as wide as the person likes, and has two lines for its name. */
export function shapeOf(view: View, size: number): Shape {
  const line = rem();
  if (view === "grid") return { least: size, height: (width) => width * 0.8 + 3.25 * line, gap: 8, heading: 0, after: 0 };
  if (view === "list") return { least: 15 * line, height: () => 2 * line, gap: 2, heading: 0, after: 0 };
  return { height: () => 2.25 * line, gap: 0, heading: 0, after: 0 };
}
