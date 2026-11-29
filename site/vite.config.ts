import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import tailwindcss from "@tailwindcss/vite";
import viteReact from "@vitejs/plugin-react";

/** The pictures come from outside site/ (docs/shots, assets/logo), and git keeps no copy in
 *  public/: copy them in whenever Vite starts, so a host that runs `vite build` itself, rather than
 *  the package's build script, still serves them. */
function pictures(): Plugin {
  const script = fileURLToPath(new URL("./scripts/assets.mjs", import.meta.url));
  return {
    name: "rtveli-pictures",
    config() {
      execFileSync(process.execPath, [script], { stdio: "inherit" });
    },
  };
}

export default defineConfig({
  server: { port: 4310 },
  plugins: [
    pictures(),
    // Every page is written out as HTML at build time, so any static host can serve dist/client.
    tanstackStart({
      prerender: { enabled: true, crawlLinks: true, failOnError: true },
      // Static hosts serve 404.html for an address that doesn't exist.
      pages: [{ path: "/404", prerender: { enabled: true, outputPath: "/404.html" } }],
    }),
    // React's plugin must come after Start's.
    viteReact(),
    tailwindcss(),
  ],
});
