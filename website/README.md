# Orither's website

The site, in ten languages, and the film that is on it. [DESIGN.md](DESIGN.md) says what it is meant to be, [SOUNDS.md](SOUNDS.md) whose recordings it plays.

```bash
pnpm install
pnpm dev
```

`pnpm dev` serves it on port 4321. A build has to know where it will be served, for its links between languages, its sitemap and its previews:

```bash
SITE=https://example.org pnpm build
```

Below a path, add `BASE=/orither`. The result is in `dist`: plain files, for any host that can send parts of a file (the film needs that).

It is served at <https://elpideus.github.io/orither/>. [website.yml](../.github/workflows/website.yml) builds and publishes it when something in this folder changes on `main`, and holds the address: a domain of its own is a change of `SITE` and `BASE` there.

## Where things are

| | |
| --- | --- |
| `src/i18n` | The words, one file for each language. `en.ts` is what the others follow. |
| `src/components/Story.astro`, `src/scene` | The opening: the desk, the phone and the way to the computer. |
| `src/components/chapters` | The page after it, one file for each chapter. |
| `src/motion` | Scrolling, sound, the gate, and the dot that goes down the page. |
| `src/assets/shots` | Orither's real window and app with made-up people. `tools/capture.mjs` takes them again. |
| `film` | The film: a page that is drawn frame by frame. |
| `public/film` | The film as it is served. |

A new language is a new file in `src/i18n`, an entry in `src/i18n/index.ts`, and a preview from `tools/stills.mjs`.

## Tools

They need `/usr/bin/chromium`, and some of them ffmpeg and ImageMagick. Each says at its top how it is used.

| | |
| --- | --- |
| `seo.mjs` | Reads a build as a search engine does: titles, languages, links, previews. Run it after every build. |
| `fit.mjs`, `lines.mjs` | Whether the words of every language fit. |
| `walk.mjs`, `gate.mjs` | Goes through the opening as a hand does. |
| `look.mjs`, `part.mjs`, `still.mjs` | Pictures of the page. |
| `stills.mjs` | The desk's own pictures, and the preview of every language. |
| `capture.mjs` | Pictures of Orither's window with `?show`. |
| `film.mjs` | Draws the film and mixes its sound, from a build with `FILM=1`. |
