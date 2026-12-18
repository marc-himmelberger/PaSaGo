import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defineConfig } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_MULTI_PORT, DEMO_PORT, OVERPASS_PORT, PORT } from "./test-env";

const address = `127.0.0.1:${PORT}`;
const demoAddress = `127.0.0.1:${DEMO_PORT}`;
const demoMultiAddress = `127.0.0.1:${DEMO_MULTI_PORT}`;

export default defineConfig({
  testDir: "./tests",
  // The default 5 s is too tight with all workers sharing the machine: software WebGL map start,
  // WASM load and the 3 s position polling are slow when cold or under load (not a product bug).
  expect: { timeout: 15_000 },
  use: {
    baseURL: `http://${address}`,
    // Software WebGL so MapLibre also renders headless in CI and WSL2.
    launchOptions: { args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"] },
  },
  webServer: [
    {
      // A fake Overpass API serving the fictional municipality.
      command: `node overpass-stub.mjs ${OVERPASS_PORT}`,
      url: `http://127.0.0.1:${OVERPASS_PORT}/health`,
      // Never adopt a server we did not start: a foreign one has foreign state (or another checkout's build).
      reuseExistingServer: false,
    },
    {
      // The server serves the built page (run `pnpm build:web` first).
      // The demo feature is compiled in for tests only (PRD FR-43); it is switched on per server by PASAGO_DEMO.
      command: "cargo run -p server --features demo",
      cwd: "..",
      env: {
        PASAGO_ADDRESS: address,
        PASAGO_WEB_DIR: "web/dist",
        PASAGO_TILES_DIR: "tiles",
        PASAGO_ADMIN_PASSWORD: ADMIN_PASSWORD,
        PASAGO_DB: join(mkdtempSync(join(tmpdir(), "pasago-e2e-")), "pasago.sqlite"),
        PASAGO_OVERPASS_URL: `http://127.0.0.1:${OVERPASS_PORT}`,
      },
      url: `http://${address}/health`,
      // Never adopt a server we did not start: a foreign one has foreign state (or another checkout's build).
      reuseExistingServer: false,
      timeout: 180_000,
    },
    {
      // A second server with the fictional demo municipality for the map tests.
      command: "cargo run -p server --features demo",
      cwd: "..",
      env: {
        PASAGO_ADDRESS: demoAddress,
        // The demo flavour of the page (keyboard simulator); the other server serves the production flavour.
        PASAGO_WEB_DIR: "web/dist-demo",
        PASAGO_TILES_DIR: "tiles",
        PASAGO_DEMO: "1",
        PASAGO_OVERPASS_URL: `http://127.0.0.1:${OVERPASS_PORT}`,
        PASAGO_ADMIN_PASSWORD: ADMIN_PASSWORD,
      },
      url: `http://${demoAddress}/health`,
      // Never adopt a server we did not start: a foreign one has foreign state (or another checkout's build).
      reuseExistingServer: false,
      timeout: 180_000,
    },
    {
      // A third demo server whose demo offers two municipalities, so the start page shows its map.
      // The spec adds the second municipality through the demo's own admin path.
      command: "cargo run -p server --features demo",
      cwd: "..",
      env: {
        PASAGO_ADDRESS: demoMultiAddress,
        PASAGO_WEB_DIR: "web/dist-demo",
        PASAGO_TILES_DIR: "tiles",
        PASAGO_DEMO: "1",
        PASAGO_DEMO_MUNICIPALITY: "Musterhausen,Zweitdorf",
        PASAGO_DB: join(mkdtempSync(join(tmpdir(), "pasago-e2e-multi-")), "pasago.sqlite"),
        PASAGO_OVERPASS_URL: `http://127.0.0.1:${OVERPASS_PORT}`,
        PASAGO_ADMIN_PASSWORD: ADMIN_PASSWORD,
      },
      url: `http://${demoMultiAddress}/health`,
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
});
