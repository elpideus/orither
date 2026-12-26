/** The path of a phone's conversation. Another phone may have one of the same number, so the phone is in it. */
export const placeOf = (phone: string, thread: number | string) => `sms/${phone}/${thread}`;

/** Which conversation of this phone the page is asked for, by what follows its id in the path. Another phone's is none. */
export const openedOn = (phone: string, rest: string): string | undefined => (rest.startsWith(`${phone}/`) ? rest.slice(phone.length + 1) : undefined);
