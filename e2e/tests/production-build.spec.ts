import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { PORT } from "../test-env";

// PRD FR-43: demo mode and the simulator are not part of production builds.
// `pnpm build:web` is the production flavour (web/dist), `pnpm --filter web build:demo`
// the demo flavour (web/dist-demo). The demo flavour proves that the markers are findable.
const MARKERS = ["pasagoScript", "simulator-hud", "create-demo-collection", "api/demo/collections", "Simulator (Seed", "pasago-demo-trace", "gps-dots", "vehicle-arrow"];
const WEB = join(import.meta.dirname, "..", "..", "web");

function files(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)],
  );
}

function containing(dir: string): string[] {
  return files(dir).filter((f) => {
    const text = readFileSync(f).toString("latin1");
    return MARKERS.some((m) => text.includes(m)) || /simulator_wasm/i.test(f);
  });
}

test("the production bundle contains no simulator and no demo start page", () => {
  expect(files(join(WEB, "dist")).length).toBeGreaterThan(0);
  expect(containing(join(WEB, "dist"))).toEqual([]);
});

test("the check finds the simulator in the demo flavour", () => {
  expect(containing(join(WEB, "dist-demo")).length).toBeGreaterThan(0);
});

test("a server that is not in demo mode creates no demo collection", async ({ request }) => {
  // The main e2e server is a demo-capable build that does not run in demo mode.
  const res = await request.post(`http://127.0.0.1:${PORT}/api/demo/collections`, { data: {} });
  expect(res.ok()).toBe(false);
});
