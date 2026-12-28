import type { APIRoute } from "astro";
import { base } from "../i18n";

export const GET: APIRoute = ({ site }) => new Response(`User-agent: *\nAllow: /\n\nSitemap: ${new URL(`${base}sitemap.xml`, site)}\n`);
