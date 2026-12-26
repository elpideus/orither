/** An error of the window as Orither's log may have it: its words can hold what somebody wrote, so they stay out. */
export interface Fault {
  kind: string;
  /** Where in Orither's own code it happened, the innermost first. */
  at: string[];
}

const INNERMOST = 6;

/** The places in a stack, as "name file.js:12:34", whichever way the browser writes them. */
function places(stack: string | null | undefined, origin: string): string[] {
  return (stack ?? "")
    .split("\n")
    .filter((line) => line.includes(`${origin}/`))
    .flatMap((line) => {
      const [, name = "", file] = /^\s*(?:at )?(?:async )?(?:([\w$.]*)(?:@| \())?.*\/([\w.-]+(?:\?[\w=.&-]*)?:\d+:\d+)\)?$/.exec(line) ?? [];
      return file ? [`${name} ${file.replace(/\?[^:]*/, "")}`.trim()] : [];
    })
    .slice(0, INNERMOST);
}

export function faultOf(error: unknown, drawn: string | null | undefined, origin: string): Fault {
  const { name = typeof error, message = "", stack } = error instanceof Error ? error : ({} as Partial<Error>);
  // React says by number what it found wrong, and in its words with what.
  const number = /React error #(\d+)/.exec(message)?.[1];
  return { kind: number ? `React error #${number}` : name, at: [...places(stack, origin), ...places(drawn, origin)] };
}
