export interface Album {
  id: string;
  name: string;
  /** Where it is on the phone, as in "DCIM/Camera". */
  folder: string;
  count: number;
}

/** What an album is called among the others: by its folder too, where another one has its name. */
export function calledAmong(albums: Album[]): (album: Album) => string {
  const many = new Map<string, number>();
  for (const { name } of albums) many.set(name, (many.get(name) ?? 0) + 1);
  return ({ name, folder }) => (many.get(name)! > 1 && folder ? `${name}, in ${folder}` : name);
}
