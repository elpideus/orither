import { FileText, Music, Plus, Video, X } from "lucide-react";
import { useState } from "react";

import { Button, IconButton, bytes, clock } from "../../../ui/kit";
import { onEscape } from "../../../ui/Menu";
import { usePlayer } from "./files";
import type { Going } from "./going";

const picture = ({ file, asFile }: Going) => !asFile && (file.kind === "image" || file.kind === "video");

function Large({ going }: { going: Going }) {
  const [failed, setFailed] = useState(false);
  const { hold } = usePlayer<HTMLVideoElement>();
  if (picture(going) && going.preview && !failed) {
    return going.file.kind === "video" ? (
      <video ref={hold} src={going.preview} controls playsInline onError={() => setFailed(true)} />
    ) : (
      <img src={going.preview} alt={going.file.name} onError={() => setFailed(true)} />
    );
  }
  const Icon = going.file.kind === "audio" ? Music : going.file.kind === "video" ? Video : FileText;
  return (
    <div className="wa-going-file">
      <Icon size={44} strokeWidth={1.25} />
      <strong>{going.file.name}</strong>
      <span className="num">{bytes(going.file.size)}</span>
    </div>
  );
}

/** The files about to be sent, over the conversation: one large, all of them below, with words for each in the box underneath. */
export function Attachments({ files, selected, busy, onSelect, onAdd, onRemove, onAsFile, onClose }: { files: Going[]; selected: number; busy: boolean; onSelect: (at: number) => void; onAdd: () => void; onRemove: (at: number) => void; onAsFile: (asFile: boolean) => void; onClose: () => void }) {
  const going = files[selected];
  const pictures = files.filter(({ file, preview }) => preview && (file.kind === "image" || file.kind === "video"));
  return (
    <div className="wa-going" role="dialog" aria-label="Files to send" onKeyDown={onEscape(onClose)}>
      <div className="wa-going-head">
        <IconButton icon={X} label="Send no files" onClick={onClose} />
        <strong>{files.length > 1 ? `${files.length} files` : (going?.file.name ?? "Getting it ready…")}</strong>
        <span className="spacer" />
        {pictures.length > 0 && (
          <label className="wa-going-as">
            <input type="checkbox" checked={pictures.every(({ asFile }) => asFile)} onChange={({ target }) => onAsFile(target.checked)} />
            Send as {pictures.length > 1 ? "files" : "a file"}, untouched
          </label>
        )}
      </div>
      <div className="wa-going-large">{going ? <Large key={going.file.token} going={going} /> : <span className="waiting" aria-label="Loading" />}</div>
      <div className="wa-going-strip">
        {files.map((file, at) => (
          <span key={file.file.token} className="wa-going-one" data-selected={at === selected}>
            <button aria-label={file.file.name} aria-pressed={at === selected} onClick={() => onSelect(at)}>
              {picture(file) && file.file.kind === "image" ? <img src={file.preview} alt="" /> : file.file.kind === "video" && file.measured.thumb ? <img src={`data:image/jpeg;base64,${file.measured.thumb}`} alt="" /> : <FileText size={20} />}
              {file.measured.seconds && <small className="num">{clock(file.measured.seconds)}</small>}
            </button>
            {files.length > 1 && (
              <button className="wa-going-out" aria-label={`Leave out ${file.file.name}`} onClick={() => onRemove(at)}>
                <X size={12} />
              </button>
            )}
          </span>
        ))}
        {busy && files.length > 0 && <span className="waiting" aria-label="Loading" />}
        <Button kind="quiet" onClick={onAdd}>
          <Plus size={16} />
          Add
        </Button>
      </div>
    </div>
  );
}
