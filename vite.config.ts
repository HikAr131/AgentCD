import { defineConfig } from "vitest/config";
import vue from "@vitejs/plugin-vue";
import { readFileSync } from "node:fs";

const version = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")).version;

export default defineConfig({
  define: { __APP_VERSION__: JSON.stringify(version) },
  plugins: [vue()],
  clearScreen: false,
  server: { port: 1430, strictPort: true },
  build: { target: "es2022" },
  test: { include: ["tests/frontend/**/*.test.ts"], environment: "happy-dom" },
});
