import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Tauri-friendly Vite configuration: a fixed dev-server port that the
// bundled webview's `devUrl` (tauri.conf.json) points at, plus the two
// settings Tauri's own scaffolds require so the desktop host and the
// browser-only `pnpm dev` path behave the same way.
export default defineConfig({
  plugins: [svelte()],
  server: {
    port: 5173,
    strictPort: true,
  },
  clearScreen: false,
});
