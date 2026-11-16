import { defineConfig } from "vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import tailwindcss from "@tailwindcss/vite";
import viteReact from "@vitejs/plugin-react";

export default defineConfig({
  server: { port: 4310 },
  plugins: [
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
