import { useCallback } from "react";

import { store, useStore, type Store } from "./store.ts";

const stores = new Map<string, Store<unknown>>();

function read<T>(name: string, fallback: T): T {
  try {
    const stored = localStorage.getItem(`orither.${name}`);
    return stored === null ? fallback : (JSON.parse(stored) as T);
  } catch {
    return fallback;
  }
}

/** One store for each choice, so that every part that shows it changes together. */
function kept<T>(name: string, fallback: T): Store<T> {
  const known = stores.get(name) ?? store<unknown>(read(name, fallback));
  stores.set(name, known);
  return known as Store<T>;
}

/** A choice that belongs to this computer and is remembered between runs. */
export function useSetting<T>(name: string, fallback: T): [T, (value: T) => void] {
  const value = useStore(kept(name, fallback));
  const set = useCallback((next: T) => remember(name, next), [name]);
  return [value, set];
}

/** Reads a remembered choice outside React. */
export function setting<T>(name: string, fallback: T): T {
  return kept(name, fallback).get();
}

export function remember<T>(name: string, value: T) {
  try {
    localStorage.setItem(`orither.${name}`, JSON.stringify(value));
  } catch {
    // Not remembered, but still in effect for now.
  }
  kept(name, value).set(value);
}

/**
 * Gives what was remembered for a phone under its old id to its new one, once that is known to be the
 * same phone. What the new one has already is only what its first moments brought.
 */
export function handOver(from: string, to: string) {
  const names = Array.from({ length: localStorage.length }, (_, at) => localStorage.key(at) ?? "")
    .filter((key) => key.startsWith("orither.") && key.endsWith(`.${from}`))
    .map((key) => key.slice("orither.".length));
  for (const name of names) {
    remember(`${name.slice(0, -from.length)}${to}`, read<unknown>(name, null));
    localStorage.removeItem(`orither.${name}`);
  }
}
