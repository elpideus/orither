// The film's words are English and part of its picture. These are the same words, at the same time, in every language.
import type { APIRoute } from "astro";
import film from "../../../film/film.json";
import { copy, locales } from "../../i18n";

export const getStaticPaths = () => Object.keys(locales).map((locale) => ({ params: { locale } }));

const clock = (time: number) => new Date(time * 1000).toISOString().slice(11, 23);
const find = (words: unknown, path: string) => path.split(".").reduce<unknown>((at, key) => (at as Record<string, unknown>)[key], words) as string;

export const GET: APIRoute = ({ params }) =>
  new Response(`WEBVTT\n\n${film.captions.map(([path, from, to]) => `${clock(Number(from))} --> ${clock(Number(to))}\n${find(copy(params.locale!), String(path))}\n`).join("\n")}`, { headers: { "content-type": "text/vtt; charset=utf-8" } });
