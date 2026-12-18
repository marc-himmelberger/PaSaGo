import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { defineConfig } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_MULTI_PORT, DEMO_PORT, OVERPASS_PORT, PORT } from "./test-env";

const address = `127.0.0.1:${PORT}`;
const demoAddress = `127.0.0.1:${DEMO_PORT}`;
const demoMultiAddress = `127.0.0.1:${DEMO_MULTI_PORT}`;

const CI = !!process.env.CI;
// A prebuilt server (CI builds it once and hands it to every shard); without it the servers are built and run by cargo.
const SERVER = process.env.PASAGO_E2E_SERVER_BIN ? resolve(process.env.PASAGO_E2E_SERVER_BIN) : undefined;
const serverCommand = SERVER ?? "cargo run -p server --features demo";

export default defineConfig({
  testDir: "./tests",
  // Honest timeouts: a failing test reports after 45 s, not after minutes. The few tests that really need
  // more (long drives) say why next to their own `test.setTimeout`.
  timeout: 45_000,
  // A whole run (or one shard) must never hang a runner.
  globalTimeout: CI ? 15 * 60_000 : 30 * 60_000,
  // Fail fast when something is broadly broken (a server down), but let isolated failures finish.
  maxFailures: CI ? 10 : 0,
  // One retry on CI only: it separates a real race (fails twice) from a flake (reported as flaky, never hidden).
  retries: CI ? 1 : 0,
  // A 2-vCPU runner shares its cores with software WebGL: two workers, not the default half of the cores.
  workers: CI ? 2 : undefined,
  reporter: CI
    ? [["list"], ["blob"], ["github"]]
    : [["list"], ...(process.env.PASAGO_E2E_JSON ? ([["json", { outputFile: process.env.PASAGO_E2E_JSON }]] as const) : [])],
  // The default 5 s is too tight with all workers sharing the machine: software WebGL map start,
  // WASM load and the 3 s position polling are slow when cold or under load (not a product bug).
  expect: { timeout: 20_000 },
  use: {
    trace: "on-first-retry",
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
      command: serverCommand,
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
      command: serverCommand,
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
      command: serverCommand,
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
