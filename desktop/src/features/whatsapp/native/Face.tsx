import { UserRound, UsersRound } from "lucide-react";
import { useState } from "react";

import { initial } from "../../../core/initial";
import { late } from "../../../ui/late";
import { pictureOf, usePictureVersions } from "../client";

/**
 * A person's or a group's picture. It is asked for only once it is about to be seen: WhatsApp gives
 * them one by one, and hundreds of chats would ask for hundreds at once.
 */
export function Face({ id, name, group, size = 40 }: { id: string; name: string; group?: boolean; size?: number }) {
  const version = usePictureVersions()[id] ?? 0;
  const src = pictureOf(id, version);
  const [broken, setBroken] = useState<string>();
  return (
    <span className="avatar" style={{ width: size, height: size, fontSize: size * 0.4 }}>
      {src && broken !== src ? (
        <img src={src} alt="" loading="lazy" width={size} height={size} onError={() => setBroken(src)} {...late} />
      ) : group ? (
        <UsersRound size={size * 0.48} strokeWidth={1.75} />
      ) : (
        (initial(name) ?? <UserRound size={size * 0.48} strokeWidth={1.75} />)
      )}
    </span>
  );
}
