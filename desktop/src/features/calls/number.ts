import { isSupportedCountry, parsePhoneNumberFromString, type CountryCode } from "libphonenumber-js/min";

/** What is dialled of a number, however it is written, and what is copied of one. */
export const dialled = (number: string) => number.replace(/[\s().\/\u2010-\u2015-]/g, "").replace(/^00/, "+");

/** Whether two numbers are one, though only one of them has its country's code. Short ones, as a bank's, have to be the same. */
export function sameNumber(one: string, other: string): boolean {
  const [a, b] = [dialled(one), dialled(other)];
  if (a === b) return true;
  const [left, right] = [a, b].map((number) => number.replace(/^(\+|0)/, ""));
  return /^\d{8,}$/.test(left) && /^\d{8,}$/.test(right) && (left.endsWith(right) || right.endsWith(left));
}

/**
 * Writes a number as phones do, with its country's code and the spaces its country uses. One without
 * the code is taken for one of [country], where that is known. What no country would call a number, as
 * a short one, reads as the phone's [contacts] write it, and a name stays a name.
 */
export function writtenAs(contacts: string[] = [], country?: string | null): (number: string) => string {
  const home = country && isSupportedCountry(country) ? country : undefined;
  const forms = new Map<string, string>();
  for (const number of contacts) if (!forms.has(dialled(number))) forms.set(dialled(number), number);
  const known = new Map<string, string>();
  return (number) => {
    const written = known.get(number) ?? international(dialled(number), home) ?? forms.get(dialled(number)) ?? number;
    known.set(number, written);
    return written;
  };
}

function international(number: string, country: CountryCode | undefined): string | undefined {
  const parsed = /^\+?\d+$/.test(number) ? parsePhoneNumberFromString(number, { defaultCountry: country, extract: false }) : undefined;
  return parsed?.isValid() ? parsed.formatInternational() : undefined;
}
