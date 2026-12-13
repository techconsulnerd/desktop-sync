import { defineConfig } from "vite";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [svelte(), tailwindcss()],
  resolve: {
    alias: [
      // shadcn-svelte registry files import utils as `$lib.js`.
      { find: /^\$lib\.js$/, replacement: fileURLToPath(new URL("./src/lib/index.ts", import.meta.url)) },
      { find: "$lib", replacement: fileURLToPath(new URL("./src/lib", import.meta.url)) },
    ],
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/.home/**", "**/home/**", "**/src-tauri/target/**", "**/.git/**"],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: process.env.TAURI_ENV_PLATFORM == "windows" ? "chrome105" : "safari13",
    minify: !process.env.TAURI_ENV_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});
