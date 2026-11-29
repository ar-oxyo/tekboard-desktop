import { defineConfig } from "vitest/config";

export default defineConfig({
  base: "/m/",
  oxc: { jsx: { runtime: "automatic", importSource: "preact" } },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
