import type { PDFDocumentProxy, PDFPageProxy, RenderTask } from "pdfjs-dist/legacy/build/pdf.mjs";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Button } from "../../ui/kit";
import { Bone, Skeleton, times } from "../../ui/Skeleton";
import { Cannot, Lost } from "./Cannot";
import type { Shown } from "./kind";
import { factorOf } from "./look";
import type { Opening } from "./pdf";
import { whyNot } from "./phone";
import { type Stage, STEP, Zoom } from "./Tools";

/** As wide as a page is comfortable to read. */
const WIDEST = 900;
const GAP = 12;
/** How high a sheet of A4 is, and with it most documents, to its width. */
const SHEET = Math.SQRT2;
const [FARTHEST, CLOSEST] = [0.4, 5];
/** Dots of one page at most: a browser engine draws no larger canvas everywhere. */
const DOTS = 16_000_000;

interface Size {
  width: number;
  height: number;
}

/** One page, drawn while it is near. */
function Page({ document, number, size, near, onSize }: { document: PDFDocumentProxy; number: number; size: Size; near: boolean; onSize: (size: Size) => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [page, setPage] = useState<PDFPageProxy>();
  const [failed, setFailed] = useState(false);
  const told = useRef(onSize);
  told.current = onSize;

  useEffect(() => {
    if (!near || page) return;
    let over = false;
    document.getPage(number).then(
      (page) => {
        if (over) return;
        const { width, height } = page.getViewport({ scale: 1 });
        told.current({ width, height });
        setPage(page);
      },
      () => over || setFailed(true),
    );
    return () => void (over = true);
  }, [document, number, near, page]);

  useEffect(() => {
    if (!near || !page || !canvas.current) return;
    const one = page.getViewport({ scale: 1 });
    const scale = Math.min((size.width / one.width) * devicePixelRatio, Math.sqrt(DOTS / (one.width * one.height)));
    const viewport = page.getViewport({ scale });
    // Drawn aside, so that the page as it was stays until the sharper one is ready.
    const aside = window.document.createElement("canvas");
    [aside.width, aside.height] = [Math.floor(viewport.width), Math.floor(viewport.height)];
    const drawing: RenderTask = page.render({ canvas: aside, viewport });
    drawing.promise.then(
      () => {
        const shown = canvas.current;
        if (!shown) return;
        [shown.width, shown.height] = [aside.width, aside.height];
        shown.getContext("2d")!.drawImage(aside, 0, 0);
      },
      (error: Error) => error.name === "RenderingCancelledException" || setFailed(true),
    );
    return () => drawing.cancel();
  }, [near, page, size.width]);

  return (
    <div className="pages-page" style={{ width: size.width, height: size.height }}>
      {near && <canvas ref={canvas} role="img" aria-label={`Page ${number}`} />}
      {failed && <p>This page does not show.</p>}
    </div>
  );
}

/** A document, page under page. */
export function Pages({ item, peer, online, room, tools, keys }: Stage & { item: Shown }) {
  const scroll = useRef<HTMLDivElement>(null);
  const [document, setDocument] = useState<PDFDocumentProxy>();
  const [sizes, setSizes] = useState<Record<number, Size>>({});
  const [zoom, setZoom] = useState(1);
  const [top, setTop] = useState(0);
  const [problem, setProblem] = useState<string>();
  const [asked, setAsked] = useState<{ answer: (password: string) => void; wrong: boolean }>();

  // One that is open stays so while the phone is away, with the pages that are here.
  const opened = useRef<Opening>(undefined);
  useEffect(() => () => opened.current?.close(), []);
  useEffect(() => {
    if (!online) return;
    if (opened.current) return opened.current.again();
    let over = false;
    let opening: Opening | undefined;
    // The part that reads documents is large, and fetched only now.
    import("./pdf")
      .then(({ openPages }) => {
        if (over) return;
        opening = openPages(item, peer, (answer, wrong) => over || setAsked({ answer, wrong }));
        return opening.document;
      })
      .then(async (found) => {
        if (!found) return;
        const first = await found.getPage(1);
        if (over) return;
        const { width, height } = first.getViewport({ scale: 1 });
        opened.current = opening;
        setSizes({ 1: { width, height } });
        setAsked(undefined);
        setProblem(undefined);
        setDocument(found);
      })
      .catch(async (error: unknown) => {
        console.warn("opening a document", error);
        const why = await whyNot(item, peer);
        if (!over) setProblem(why ?? "");
      });
    return () => {
      over = true;
      if (opening !== opened.current) opening?.close();
    };
  }, [item, peer, online]);

  const width = Math.min(WIDEST, room.width - 48) * zoom;
  // A page is taken to be like the first one until it is seen.
  const places = useMemo(() => {
    const first = sizes[1];
    let at = GAP;
    return Array.from({ length: first ? (document?.numPages ?? 0) : 0 }, (_, index) => {
      const { width: w, height: h } = sizes[index + 1] ?? first;
      const place = { top: at, height: (width * h) / w };
      at += place.height + GAP;
      return place;
    });
  }, [document, sizes, width]);
  const near = (place: { top: number; height: number }) => place.top < top + room.height * 2 && place.top + place.height > top - room.height;
  const here = Math.max(1, places.findLastIndex((place) => place.top <= top + room.height / 2) + 1);

  // What is under the pointer, or in the middle, stays there while the pages grow.
  const anchor = useRef<{ part: number; at: number; across: number; x: number }>(undefined);
  const by = (factor: number, at = room.height / 2, x = room.width / 2) => {
    const box = scroll.current;
    if (!box) return;
    anchor.current = { part: (box.scrollTop + at) / box.scrollHeight, at, across: (box.scrollLeft + x) / box.scrollWidth, x };
    setZoom((zoom) => Math.min(CLOSEST, Math.max(FARTHEST, zoom * factor)));
  };
  useLayoutEffect(() => {
    const box = scroll.current;
    if (!box || !anchor.current) return;
    box.scrollTop = anchor.current.part * box.scrollHeight - anchor.current.at;
    box.scrollLeft = anchor.current.across * box.scrollWidth - anchor.current.x;
    anchor.current = undefined;
  }, [zoom]);

  const latest = useRef(by);
  latest.current = by;
  useEffect(() => {
    const box = scroll.current;
    if (!box) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const { left, top } = box.getBoundingClientRect();
      latest.current(factorOf(event), event.clientY - top, event.clientX - left);
    };
    box.addEventListener("wheel", wheel, { passive: false });
    return () => box.removeEventListener("wheel", wheel);
  }, [document]);

  useEffect(() => {
    const mine = ({ key }: KeyboardEvent) => {
      if (key === "+" || key === "=") by(STEP);
      else if (key === "-") by(1 / STEP);
      else if (key === "0") by(1 / zoom);
      else return false;
      return true;
    };
    keys.current = mine;
    return () => {
      if (keys.current === mine) keys.current = null;
    };
  });

  if (problem) return <Lost item={item} why={problem} online={online} />;
  if (problem === "") return <Cannot item={item} title="This document does not show here" online={online} />;
  if (asked) return <Password wrong={asked.wrong} onAnswer={(password) => (setAsked(undefined), asked.answer(password))} />;
  if (!document && !online) return <p className="viewer-away" role="status">The phone is not connected.</p>;
  if (!document) {
    return (
      <Skeleton className="pages" on="surface" open="down">
        {times(Math.ceil(room.height / (width * SHEET)), (at) => (
          <Bone key={at} className="pages-page" width={width} height={width * SHEET} style={{ borderRadius: 0 }} />
        ))}
      </Skeleton>
    );
  }
  return (
    <>
      <div ref={scroll} className="pages" tabIndex={0} role="document" aria-label={item.name} onScroll={({ currentTarget }) => setTop(currentTarget.scrollTop)}>
        {places.map((place, index) => (
          <Page
            key={index}
            document={document}
            number={index + 1}
            size={{ width, height: place.height }}
            near={near(place)}
            onSize={(size) => setSizes((sizes) => (sizes[index + 1] ? sizes : { ...sizes, [index + 1]: size }))}
          />
        ))}
      </div>
      <span className="pages-count num" role="status">
        {here} of {document.numPages}
      </span>
      {!online && (
        <p className="viewer-away" role="status">
          The phone is not connected. Pages that are not here yet come once it is back.
        </p>
      )}
      <Zoom tools={tools} percent={Math.round(zoom * 100)} whole={zoom === 1} onBy={by} onWhole={() => by(1 / zoom)} />
    </>
  );
}

/** A document that is locked says so, and opens with its password, which goes nowhere else. */
function Password({ wrong, onAnswer }: { wrong: boolean; onAnswer: (password: string) => void }) {
  const [password, setPassword] = useState("");
  return (
    <form className="viewer-cannot" onSubmit={(event) => (event.preventDefault(), onAnswer(password))}>
      <h2>{wrong ? "That was not the password" : "This document has a password"}</h2>
      <div>
        <input className="field" type="password" autoFocus aria-label="Password" value={password} onChange={(event) => setPassword(event.target.value)} />
        <Button kind="primary" type="submit" disabled={!password}>
          Open
        </Button>
      </div>
    </form>
  );
}
