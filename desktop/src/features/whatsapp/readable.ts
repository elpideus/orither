import { writtenAs } from "../calls/number.ts";

/** Where WhatsApp's answers name somebody. */
const NAMING = new Set(["from", "name", "number", "title"]);
/** Somebody without a name goes by their number, always with its country's code. */
const BARE = /^\+\d+$/;
const written = writtenAs();

/** What the computer told of WhatsApp, with every number in it as numbers are shown everywhere. */
export function readable<T>(told: T): T {
  if (Array.isArray(told)) return told.map(readable) as T;
  if (typeof told !== "object" || told === null) return told;
  const entries = Object.entries(told).map(([key, value]) => [key, typeof value === "string" && NAMING.has(key) && BARE.test(value) ? written(value) : readable(value)]);
  return Object.fromEntries(entries) as T;
}
