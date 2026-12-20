import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";
export default defineConfig({
  plugins: [svelte()],
  server: { strictPort: true },
  resolve: { conditions: ["browser", "module", "development|production"] },
  test: { environment: "jsdom" },
});
