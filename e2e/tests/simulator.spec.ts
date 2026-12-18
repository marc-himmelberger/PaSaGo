import { expect, test } from "@playwright/test";
import { DEMO_URL } from "../test-env";
import { sharePosition } from "../helpers";

// The server in demo mode with the demo flavour of the page (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

type Vehicle = { team_name: string; position: { lon: number; lat: number } | null };

test("a simulated vehicle is steered with the keyboard and appears live for others", async ({ browser, page }) => {
  test.setTimeout(120_000);
  // Demo mode: the start page creates a demo collection on the fictional municipality.
  // It drops straight in (no questions); seed and noise come from the hash.
  await page.goto("/#demo?seed=7&noise=0");
  await page.waitForURL(/#join\//);
  const token = page.url().split("#join/")[1];
  // The demo prefills the dialogs but still shows them.
  await expect(page.getByTestId("nickname")).toHaveValue("Demo");
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await page.getByTestId("new-vehicle").click();
  await expect(page.getByTestId("team-name")).toHaveValue("DemOkto");
  await expect(page.getByTestId("icon-octopus")).toHaveAttribute("aria-checked", "true");
  await page.getByTestId("team-name").fill("Simulierte Raben");
  await page.getByTestId("icon-owl").click();
  await page.getByRole("button", { name: "Anlegen" }).click();

  // Ben joins the same collection in another window, without simulator.
  const ben = await (await browser.newContext({ baseURL: DEMO_URL })).newPage();
  await ben.goto(`/#join/${token}`);
  await ben.getByTestId("nickname").fill("Ben");
  await ben.getByRole("button", { name: "Beitreten" }).click();
  await expect(ben.getByTestId("positions")).toBeVisible();
  const positions = () =>
    ben.evaluate(async (t) => {
      const session = localStorage.getItem(`pasago-session-${t}`) ?? "";
      const res = await fetch(`/api/collections/${t}/positions`, { headers: { "X-Session": session } });
      return (await res.json()).vehicles as Vehicle[];
    }, token);

  await sharePosition(page);
  await expect(page.getByTestId("simulator-hud")).toBeVisible();
  const marker = ben.locator(".vehicle-marker");
  await expect(marker).toHaveCount(1);
  await expect(marker).toContainText("Simulierte Raben");

  // Without noise the vehicle stands exactly at the start of the simulator (Hauptstrasse, south end).
  await expect.poll(async () => (await positions())[0]?.position?.lat).toBeCloseTo(47.0, 6);

  // Holding W drives north: the position seen by Ben moves along the street.
  await page.keyboard.down("w");
  await expect.poll(async () => (await positions())[0]?.position?.lat ?? 0, { timeout: 30_000 }).toBeGreaterThan(47.0004);
  await page.keyboard.up("w");
});

test("a server in demo mode creates demo collections", async ({ request }) => {
  const created = await request.post("/api/demo/collections", { data: {} });
  expect(created.status()).toBe(201);
});
