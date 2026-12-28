import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

import { derive } from "./src/core/palette";
import { themeOf } from "./src/dev/states";

/** What the viewer of documents (`features/viewer/pdf.ts`) looks for beside the page when a document needs it. */
function besidePdf(): Plugin {
  const from = join(import.meta.dirname, "node_modules/pdfjs-dist");
  const files = ["cmaps", "standard_fonts", "wasm"].flatMap((folder) =>
    readdirSync(join(from, folder))
      // No code but JavaScript runs in the page, and documents run none.
      .filter((name) => !name.endsWith(".wasm") && !name.startsWith("quickjs"))
      // The Liberation fonts have an agreement of their own, and computers have a font to stand in for Helvetica.
      .filter((name) => !name.toLowerCase().includes("liberation"))
      .map((name) => `${folder}/${name}`),
  );
  return {
    name: "beside-pdf",
    configureServer: ({ middlewares }) =>
      void middlewares.use("/pdf/", (request, response, next) => {
        const file = files.find((file) => request.url?.split("?", 1)[0] === `/${file}`);
        if (!file) return next();
        if (file.endsWith(".js")) response.setHeader("Content-Type", "text/javascript");
        response.end(readFileSync(join(from, file)));
      }),
    generateBundle() {
      for (const file of files) this.emitFile({ type: "asset", fileName: `pdf/${file}`, source: readFileSync(join(from, file)) });
    },
  };
}

/**
 * What the pretend phones (`src/dev`) need from outside the page: the colours that theme.rs gives it before
 * anything else, and with `?slow` pictures that take their time.
 */
function pretended(): Plugin {
  return {
    name: "pretended",
    apply: "serve",
    transformIndexHtml(_, { originalUrl }) {
      const theme = themeOf(new URL(originalUrl ?? "/", "http://localhost").searchParams);
      if (!theme) return [];
      const colors = { "--bg": theme.window, "--splash": theme.window, "--mark": derive(theme)["--accent-ink"] };
      const paint = `Object.entries(${JSON.stringify(colors)}).forEach((color) => document.documentElement.style.setProperty(...color));`;
      return [{ tag: "script", injectTo: "head-prepend", children: paint }];
    },
    configureServer: ({ middlewares }) =>
      void middlewares.use("/slow/", (request, response) => {
        const { pathname, searchParams } = new URL(request.url ?? "/", "http://localhost");
        const to = searchParams.get("to") ?? "";
        setTimeout(() => {
          const [, type, base64, body] = /^data:([^;,]+)[^,]*?(;base64)?,(.*)$/s.exec(to) ?? [];
          if (!type) return response.writeHead(302, { Location: to }).end();
          response.setHeader("Content-Type", type);
          response.end(base64 ? Buffer.from(body, "base64") : decodeURIComponent(body));
        }, Number(pathname.slice(1)));
      }),
  };
}

export default defineConfig({
  plugins: [react(), besidePdf(), pretended()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
});
