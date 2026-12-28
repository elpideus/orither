import { en, type Copy } from "./en";

/** Every language file beside this one. One that is missing is a language the site does not have. */
const found = import.meta.glob<Record<string, Copy>>(["./*.ts", "!./index.ts", "!./words.ts", "!./en.ts"], { eager: true });

interface Locale { /** In the address; English has none. */ path: string; /** For `<html lang>` and for Open Graph. */ lang: string; og: string; name: string; /** Whom search engines should show it to. */ countries: string[]; slugs: { features: string; brand: string } }

const all: Record<string, Locale> = {
  en: { path: "", lang: "en", og: "en_GB", name: "English", countries: ["en", "x-default"], slugs: { features: "features", brand: "brand" } },
  it: { path: "it", lang: "it", og: "it_IT", name: "Italiano", countries: ["it", "it-IT", "it-CH"], slugs: { features: "funzioni", brand: "marchio" } },
  de: { path: "de", lang: "de", og: "de_DE", name: "Deutsch", countries: ["de", "de-DE", "de-AT", "de-CH"], slugs: { features: "funktionen", brand: "marke" } },
  fr: { path: "fr", lang: "fr", og: "fr_FR", name: "Français", countries: ["fr", "fr-FR", "fr-BE", "fr-CH", "fr-CA"], slugs: { features: "fonctionnalites", brand: "marque" } },
  es: { path: "es", lang: "es", og: "es_ES", name: "Español (España)", countries: ["es", "es-ES"], slugs: { features: "funciones", brand: "marca" } },
  // Google knows no hreflang for Latin America as a whole, so its countries are named one by one.
  "es-419": { path: "es-419", lang: "es-419", og: "es_LA", name: "Español (Latinoamérica)", countries: ["es-MX", "es-AR", "es-CO", "es-CL", "es-PE", "es-VE", "es-EC", "es-UY", "es-GT", "es-CR", "es-DO", "es-BO", "es-PY", "es-US"], slugs: { features: "funciones", brand: "marca" } },
  "pt-br": { path: "pt-br", lang: "pt-BR", og: "pt_BR", name: "Português (Brasil)", countries: ["pt", "pt-BR"], slugs: { features: "recursos", brand: "marca" } },
  "pt-pt": { path: "pt-pt", lang: "pt-PT", og: "pt_PT", name: "Português (Portugal)", countries: ["pt-PT", "pt-AO", "pt-MZ"], slugs: { features: "funcionalidades", brand: "marca" } },
  nl: { path: "nl", lang: "nl", og: "nl_NL", name: "Nederlands", countries: ["nl", "nl-NL", "nl-BE"], slugs: { features: "functies", brand: "merk" } },
  pl: { path: "pl", lang: "pl", og: "pl_PL", name: "Polski", countries: ["pl", "pl-PL"], slugs: { features: "funkcje", brand: "marka" } },
};

const words: Record<string, Copy> = { en };
for (const [file, module] of Object.entries(found)) words[file.slice(2, -3)] = Object.values(module)[0];

export const locales = Object.fromEntries(Object.entries(all).filter(([id]) => id in words));
export type Which = "home" | "features" | "brand";

export const copy = (locale: string): Copy => words[locale];
export const base = import.meta.env.BASE_URL.replace(/\/?$/, "/");
/** The address of a page in a language, from the site's root. With the slash at its end: every page is a folder, and GitHub Pages sends whoever asks without it on to the one with it. */
export function address(locale: string, which: Which = "home") {
  const { path, slugs } = locales[locale];
  return base + [path, which === "home" ? "" : slugs[which]].filter(Boolean).map((part) => `${part}/`).join("");
}
export const pages = () => Object.keys(locales).flatMap((locale) => (["home", "features", "brand"] as const).map((which) => ({ locale, which })));
export type { Copy };
