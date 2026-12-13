import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defineConfig } from "@playwright/test";
import { ADMIN_PASSWORD } from "./test-env";

const address = "127.0.0.1:4173";
const overpassPort = 4174;
const demoAddress = "127.0.0.1:4175";

export default defineConfig({
  testDir: "./tests",
  use: {
    baseURL: `http://${address}`,
    // Software WebGL so MapLibre also renders headless in CI and WSL2.
    launchOptions: { args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"] },
  },
  webServer: [
    {
      // A fake Overpass API serving the fictional municipality.
      command: `node overpass-stub.mjs ${overpassPort}`,
      url: `http://127.0.0.1:${overpassPort}/health`,
      reuseExistingServer: !process.env.CI,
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
        PASAGO_OVERPASS_URL: `http://127.0.0.1:${overpassPort}`,
      },
      url: `http://${address}/health`,
      reuseExistingServer: !process.env.CI,
      timeout: 180_000,
    },
    {
      // A second server with the fictional demo municipality for the map tests.
      command: "cargo run -p server --features demo",
      cwd: "..",
      env: {
        PASAGO_ADDRESS: demoAddress,
        PASAGO_WEB_DIR: "web/dist",
        PASAGO_TILES_DIR: "tiles",
        PASAGO_DEMO: "1",
        PASAGO_ADMIN_PASSWORD: ADMIN_PASSWORD,
      },
      url: `http://${demoAddress}/health`,
      reuseExistingServer: !process.env.CI,
      timeout: 180_000,
    },
  ],
});
