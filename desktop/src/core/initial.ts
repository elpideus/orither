/** What stands for somebody without a picture: the first letter or digit of the name. A bare number has none. */
export function initial(name: string): string | undefined {
  if (/^[+\d\s().-]*$/.test(name)) return undefined;
  return /[\p{L}\p{N}]/u.exec(name)?.[0].toUpperCase();
}
