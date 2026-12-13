import { defineConfig } from "@playwright/test";

const address = "127.0.0.1:4173";

export default defineConfig({
  testDir: "./tests",
  use: {
    baseURL: `http://${address}`,
    // Software WebGL so MapLibre also renders headless in CI and WSL2.
    launchOptions: { args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"] },
  },
  // The server serves the built page (run `pnpm build:web` first).
  webServer: {
    // The demo feature is compiled in for tests only (PRD FR-43).
    command: "cargo run -p server --features demo",
    cwd: "..",
    env: { PASAGO_ADDRESS: address, PASAGO_WEB_DIR: "web/dist", PASAGO_TILES_DIR: "tiles", PASAGO_DEMO: "1" },
    url: `http://${address}/health`,
    reuseExistingServer: !process.env.CI,
    timeout: 180_000,
  },
});
