import { getDocument, GlobalWorkerOptions, PasswordResponses, PDFDataRangeTransport, type PDFDocumentLoadingTask, type PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import worker from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";

import type { Shown } from "./kind";
import { about, itself, part } from "./phone";

GlobalWorkerOptions.workerSrc = worker;

/** What `vite.config.ts` puts beside the page: letters and picture formats that a document may count on. */
const BESIDE = new URL("/pdf/", location.href).href;

/** Asks the phone for the parts of a document as they are needed. */
class Parts extends PDFDataRangeTransport {
  readonly #item: Shown;
  readonly #peer: string | undefined;
  readonly #failed: (error: unknown) => void;
  #missing: [begin: number, end: number][] = [];

  constructor(item: Shown, size: number, peer: string | undefined, failed: (error: unknown) => void) {
    super(size, null);
    this.#item = item;
    this.#peer = peer;
    this.#failed = failed;
  }

  override requestDataRange(begin: number, end: number) {
    part(this.#item, begin, end - begin, this.#peer).then(
      (some) => this.onDataRange(begin, new Uint8Array(some)),
      (error: unknown) => {
        this.#missing.push([begin, end]);
        this.#failed(error);
      },
    );
  }

  /** Asks for what did not come before. */
  again() {
    for (const [begin, end] of this.#missing.splice(0)) this.requestDataRange(begin, end);
  }
}

export interface Opening {
  document: Promise<PDFDocumentProxy>;
  /** The phone is back: what it still owes is asked for once more. */
  again: () => void;
  close: () => void;
}

/** Opens a document that stays on the phone. `ask` is called for one with a password, again after a wrong one. */
export function openPages(item: Shown, peer: string | undefined, ask: (answer: (password: string) => void, wrong: boolean) => void): Opening {
  let task: PDFDocumentLoadingTask | undefined;
  let parts: Parts | undefined;
  let closed = false;
  const document = (async () => {
    const known = await about(item, peer);
    const broken = Promise.withResolvers<never>();
    broken.promise.catch(() => {});
    if (known) parts = new Parts(item, known.size, peer, broken.reject);
    const where = parts ? { range: parts } : { url: itself(item, peer) };
    if (closed) throw new Error("closed");
    task = getDocument({
      ...where,
      // Only what is looked at, not the rest of a long document.
      disableAutoFetch: true,
      disableStream: true,
      rangeChunkSize: 256 * 1024,
      cMapUrl: `${BESIDE}cmaps/`,
      standardFontDataUrl: `${BESIDE}standard_fonts/`,
      wasmUrl: `${BESIDE}wasm/`,
      // The page may run no code but its own, and this counts as other.
      useWasm: false,
    });
    task.onPassword = (answer: (password: string) => void, why: number) => ask(answer, why === PasswordResponses.INCORRECT_PASSWORD);
    return Promise.race([task.promise, broken.promise]);
  })();
  return {
    document,
    again: () => parts?.again(),
    close: () => {
      closed = true;
      void task?.destroy();
    },
  };
}
