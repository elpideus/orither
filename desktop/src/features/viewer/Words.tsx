import { useEffect, useState } from "react";

import { Button, bytes } from "../../ui/kit";
import { filling, Skeleton, times, uneven, Words as Said } from "../../ui/Skeleton";
import { Cannot, Lost } from "./Cannot";
import type { Shown } from "./kind";
import { download, part, whyNot } from "./phone";
import type { Stage } from "./Tools";
import { decoded } from "./decoded";

/** As much of a file as anybody reads in a window like this. */
const MOST = 512 * 1024;

/** Lines as they are in most files: a few words, or as long as there is room, with some left empty. */
const Lines = () => (
  <Skeleton className="words" on="surface" open="down">
    <pre>{times(filling(20), (at) => (at % 6 === 4 ? <br key={at} /> : <Said key={at} wide={uneven(at, 24, 98)} />))}</pre>
  </Skeleton>
);

/** The words of a file, or its first ones. */
export function Words({ item, peer, online }: Stage & { item: Shown }) {
  const [words, setWords] = useState<string>();
  const [why, setWhy] = useState<string>();
  const cut = (item.size ?? 0) > MOST;

  useEffect(() => {
    if (!online || words !== undefined) return;
    let over = false;
    part(item, 0, MOST, peer).then(
      // A phone too old to send a part sends all of it.
      (all) => {
        if (over) return;
        setWhy(undefined);
        setWords(decoded(all.slice(0, MOST), all.byteLength >= MOST));
      },
      async () => {
        const reason = await whyNot(item, peer);
        if (!over) setWhy(reason ?? "");
      },
    );
    return () => void (over = true);
  }, [item, peer, online, words]);

  if (why) return <Lost item={item} why={why} online={online} />;
  if (why === "") return <Cannot item={item} title="This file did not come" online={online} />;
  if (words === undefined) return online ? <Lines /> : null;
  return (
    <div className="words" tabIndex={0} role="document" aria-label={item.name}>
      {words === "" ? <p className="dim">This file is empty.</p> : <pre className="selectable">{words}</pre>}
      {cut && (
        <p className="words-rest">
          This is the first {bytes(MOST)} of {bytes(item.size ?? 0)}.
          <Button onClick={() => download([item])}>Download all of it</Button>
        </p>
      )}
    </div>
  );
}
