import { useEffect } from "react";

import { media, useCall, useNotice, type Remote } from "../../core/link";
import { store, useStore } from "../../core/store";
import { writtenAs } from "./number";
import type { Sims } from "./state";

export interface Contact {
  id: string;
  name: string;
  picture: boolean;
  numbers: { number: string; label: string }[];
  apps: { data: string; app: string; appLabel: string; video: boolean }[];
}

/** More than anybody has. Without a limit a phone tells of a few only. */
const ALL = 100_000;

/** The phone's contacts, all of them, asked for anew when it says that they changed or may be read now. */
export function useContacts(): Remote<Contact[]> {
  const contacts = useCall<Contact[]>("calls", "contacts", { limit: ALL });
  useNotice("calls", "contacts-changed", contacts.reload);
  useNotice("access", "changed", contacts.reload);
  return contacts;
}

const written = store(writtenAs());

/** Keeps [useWritten] true; mounted once. */
export function useFollowNumbers() {
  const { data } = useContacts();
  const country = useCall<Sims>("calls", "sims").data?.country;
  useEffect(() => written.set(writtenAs((data ?? []).flatMap(({ numbers }) => numbers.map(({ number }) => number)), country)), [data, country]);
}

/** Writes numbers the one way they are shown, and leaves names alone. It is for the eye: what is dialled, written to or copied is not. */
export const useWritten = () => useStore(written);

export const contactPicture = ({ id, picture }: Contact) => (picture ? media.url("calls", "contact-picture", { id }) : undefined);
