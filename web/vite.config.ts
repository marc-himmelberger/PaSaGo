import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// `vite build --mode demo` builds the demo flavour (keyboard simulator, demo start page; PRD FR-43).
// Every other build is the production flavour: __PASAGO_DEMO__ is false and everything
// under src/demo/ resolves to an empty module, so neither the simulator code nor its WASM
// reaches the bundle (checked by e2e/tests/production-build.spec.ts).
const EMPTY = "\0pasago-no-demo";
const withoutDemo: Plugin = {
  name: "pasago-without-demo",
  enforce: "pre",
  resolveId: (source) => (/(^|\/)demo\//.test(source) ? EMPTY : null),
  load: (id) => (id === EMPTY ? "export default undefined;" : null),
};

export default defineConfig(({ mode }) => ({
  plugins: [...(mode === "demo" ? [] : [withoutDemo]), svelte()],
  define: { __PASAGO_DEMO__: JSON.stringify(mode === "demo") },
  build: { outDir: mode === "demo" ? "dist-demo" : "dist" },
  server: { proxy: {
      "/health": "http://127.0.0.1:3000",
      "/api": "http://127.0.0.1:3000",
      "/tiles": "http://127.0.0.1:3000",
    } },
}));
