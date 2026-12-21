import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vitest/config";

const host = process.env.TAURI_DEV_HOST;
const { version } = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")) as { version: string };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },
  // Tauri expects a fixed port and prints its own Rust errors.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  // The app version (package.json is also Tauri's version source), shown in the sidebar.
  define: { __NOVA_VERSION__: JSON.stringify(version) },
  build: {
    rolldownOptions: {
      // One page per window: the dashboard, NOVA's engine page (never shown), Nova Island, the dock, the desktop's widgets, the guide overlay and the pulse overlay.
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        assistant: fileURLToPath(new URL("./assistant.html", import.meta.url)),
        island: fileURLToPath(new URL("./island.html", import.meta.url)),
        dock: fileURLToPath(new URL("./dock.html", import.meta.url)),
        desktop: fileURLToPath(new URL("./desktop.html", import.meta.url)),
        guide: fileURLToPath(new URL("./guide.html", import.meta.url)),
        pulse: fileURLToPath(new URL("./pulse.html", import.meta.url)),
      },
    },
  },
  test: {
    environment: "jsdom",
    // One jsdom per worker with per-file VM isolation; far faster than a fresh environment per file.
    pool: "vmThreads",
    setupFiles: ["./src/test/setup.ts"],
    css: false,
    restoreMocks: true,
    // The phone app (React Native) has its own Jest; the shared package runs here.
    include: ["src/**/*.test.{ts,tsx}", "packages/*/src/**/*.test.ts"],
  },
});
