import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";
export default defineConfig({
  plugins: [svelte()],
  server: { strictPort: true },
  resolve: { conditions: process.env.VITEST ? ["browser"] : [] },
  test: { environment: "jsdom" },
});
