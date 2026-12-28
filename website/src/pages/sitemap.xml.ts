import type { APIRoute } from "astro";
import { address, locales, pages } from "../i18n";

/** Every page, and beside each the same page in the other languages. */
export const GET: APIRoute = ({ site }) => {
  const full = (path: string) => new URL(path, site).href;
  const urls = pages().map(({ locale, which }) => {
    const others = Object.entries(locales).flatMap(([id, { countries }]) => countries.map((one) => `    <xhtml:link rel="alternate" hreflang="${one}" href="${full(address(id, which))}"/>`));
    return `  <url>\n    <loc>${full(address(locale, which))}</loc>\n${others.join("\n")}\n  </url>`;
  });
  return new Response(`<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n${urls.join("\n")}\n</urlset>\n`, { headers: { "Content-Type": "application/xml" } });
};
