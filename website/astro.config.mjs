import { defineConfig } from "astro/config";

// Where the site is served from is given at build time: SITE=https://… and, below a path, BASE=/orither.
export default defineConfig({
  site: process.env.SITE ?? "http://localhost:4400",
  base: process.env.BASE ?? "/",
  trailingSlash: "ignore",
  build: { inlineStylesheets: "auto" },
  // The film's stage is a page only while developing, and in the build that the film is drawn from (FILM=1).
  integrations: [{ name: "film", hooks: { "astro:config:setup": ({ command, injectRoute }) => { if (command === "dev" || process.env.FILM) injectRoute({ pattern: "/film-stage", entrypoint: "./film/Film.astro" }); } } }],
  devToolbar: { enabled: false },
  server: { port: 4321 },
});
