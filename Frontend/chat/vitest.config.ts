import { defineConfig } from "vitest/config";

// The unit tests cover the modules that do not touch the DOM: filters, message ordering and the
// server-event parser. Everything that needs a browser (the components, the wasm renderer) is
// exercised by the app itself.
export default defineConfig({
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
