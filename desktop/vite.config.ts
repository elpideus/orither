import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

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

export default defineConfig({
  plugins: [react(), besidePdf()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
});
