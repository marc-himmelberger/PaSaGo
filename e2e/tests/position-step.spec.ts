import { mkdirSync } from "node:fs";
import { expect, test, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { chooseTool, openTab, readPad, screenOf } from "../helpers";

// The guided flow after joining: vehicle, then the position step (share the GPS or work by hand),
// then the area. The choice is remembered per collection on the device.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const SHOTS = process.env.PASAGO_SHOTS; // a directory: also writes screenshots there
const FICTIONAL_POSITION = { latitude: 47.0, longitude: 8.0, accuracy: 10 };

async function shot(page: Page, name: string) {
  if (!SHOTS) return;
  mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: `${SHOTS}/${name}.png` });
}

async function collection(request: APIRequestContext, day: string, withAreas = true) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Positionsschritt ${day}` } })
  ).json();
  if (withAreas) {
    for (const [name, w, e] of [
      ["Nord", 7.999, 8.0006],
      ["Süd", 8.0006, 8.004],
    ] as const) {
      await request.post(`/api/admin/layouts/${layout.id}/areas`, {
        headers: AUTH,
        data: { name, polygon: [[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]] },
      });
    }
  }
  return (await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })
  ).json()) as { token: string; join_path: string };
}

async function join(
  browser: Browser,
  path: string,
  options: { viewport?: { width: number; height: number }; geolocation?: boolean; nickname?: string } = {},
) {
  const context = await browser.newContext({
    baseURL: DEMO_URL,
    viewport: options.viewport ?? { width: 390, height: 844 },
    hasTouch: true,
    isMobile: true,
    deviceScaleFactor: 2,
    ...(options.geolocation ? { permissions: ["geolocation"], geolocation: FICTIONAL_POSITION } : {}),
  });
  const page = await context.newPage();
  await page.goto(path);
  await page.getByTestId("nickname").fill(options.nickname ?? "Anna");
  await page.getByRole("button", { name: "Beitreten" }).tap();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await readPad(page);
  return page;
}

async function newVehicle(page: Page) {
  await page.getByTestId("new-vehicle").tap();
  await page.getByTestId("team-name").fill("Rote Raben");
  await page.getByRole("button", { name: "Anlegen" }).tap();
  await expect(page.getByTestId("tab-vehicle")).toContainText("Rote Raben");
}

/** The share of the window the map keeps visible above the sheet. */
async function mapShare(page: Page) {
  await page.waitForTimeout(700); // the sheet eases
  const [hud, sheet, map] = await Promise.all(["hud", "sheet", "map"].map(async (id) => (await page.getByTestId(id).boundingBox())!));
  return (sheet.y - (hud.y + hud.height)) / map.height;
}

test("after creating a vehicle the position step explains the choice with two big buttons", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-01");
  const page = await join(browser, c.join_path);
  await expect(page.getByTestId("next-step-vehicle")).toContainText("Schritt 1 von 3");
  await newVehicle(page);
  const step = page.getByTestId("next-step-position");
  await expect(step).toBeVisible();
  await expect(step).toContainText("Schritt 2 von 3");
  await expect(step).toContainText("GPS");
  await expect(step).toContainText("von Hand");
  await expect(step).toContainText("niemand sieht dein Fahrzeug");
  for (const id of ["position-yes", "position-skip"]) {
    const box = (await page.getByTestId(id).boundingBox())!;
    expect(box.height, id).toBeGreaterThanOrEqual(44);
  }
  await expect(page.getByTestId("tab-vehicle").locator(".dot")).toBeVisible();
  // The permanent switch waits until the step is answered, and the area step is not shown yet.
  await expect(page.getByTestId("share-position")).toBeHidden();
  await expect(page.getByTestId("next-step-claim")).toBeHidden();
  // The browser has not been asked for the position yet.
  await expect(page.getByTestId("position-step-error")).toBeEmpty();
});

test("joining an existing vehicle leads to the position step as well", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-02");
  const anna = await join(browser, c.join_path);
  await newVehicle(anna);
  const ben = await join(browser, c.join_path, { nickname: "Ben" });
  await ben.getByTestId("join-vehicle").tap();
  await expect(ben.getByTestId("next-step-position")).toBeVisible();
});

test("yes starts sharing and moves on to the area step", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-03");
  const page = await join(browser, c.join_path, { geolocation: true });
  await newVehicle(page);
  await page.getByTestId("position-yes").tap();
  await expect(page.getByTestId("next-step-position")).toHaveCount(0);
  await expect(page.getByTestId("next-step-claim")).toBeVisible();
  await expect(page.getByTestId("next-step-claim")).toContainText("Schritt 3 von 3");
  await expect(page.locator(".vehicle-marker")).toHaveCount(1);
  // The permanent control is there again, directly under the vehicle card.
  await openTab(page, "vehicle");
  await expect(page.getByTestId("stop-sharing")).toBeVisible();
  // Measured together after the sheet has settled (it may still scroll to the top).
  await expect(async () => {
    const vehicle = (await page.getByTestId("vehicle").first().boundingBox())!;
    const position = (await page.getByTestId("positions").boundingBox())!;
    expect(position.y).toBeGreaterThanOrEqual(vehicle.y + vehicle.height - 1);
    expect(position.y - (vehicle.y + vehicle.height)).toBeLessThan(40);
  }).toPass({ timeout: 10_000 });
});

test("in the demo the keyboard simulator answers yes", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-04");
  const page = await join(browser, c.join_path.replace("#", "?simulator#"));
  await newVehicle(page);
  await page.getByTestId("position-yes").tap();
  await expect(page.getByTestId("next-step-claim")).toBeVisible();
});

test("skip moves on to the area step, manual marking still works, and the switch can be used later", async ({ request, browser }) => {
  test.setTimeout(90_000);
  const c = await collection(request, "2027-11-05");
  const page = await join(browser, c.join_path, { geolocation: true });
  await newVehicle(page);
  await page.getByTestId("position-skip").tap();
  await expect(page.getByTestId("next-step-position")).toHaveCount(0);
  await expect(page.getByTestId("next-step-claim")).toBeVisible();
  await expect(page.locator(".vehicle-marker")).toHaveCount(0);
  await page.getByTestId("claim-button").first().tap();
  await expect(page.getByTestId("next-step-claim")).toHaveCount(0);

  // Marking by hand: tap Hauptstrasse.
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${c.token}`);
  const view = await (await request.get(`/api/collections/${c.token}`, { headers: { "X-Session": session! } })).json();
  await chooseTool(page, "tap");
  const at = screenOf(page, view.collection_point, 8.0, 47.0004);
  await page.waitForTimeout(700);
  await page.touchscreen.tap(at.x, at.y);
  await expect(page.getByTestId("mark-feedback")).toContainText("markiert");

  // Skipping can be undone later with the normal control.
  await openTab(page, "vehicle");
  await expect(page.getByTestId("share-position")).toBeVisible();
  await page.getByTestId("share-position").tap();
  await expect(page.getByTestId("stop-sharing")).toBeVisible();
});

test("without areas the collection has two steps: vehicle and position", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-06", false);
  const page = await join(browser, c.join_path);
  await expect(page.getByTestId("next-step-vehicle")).toContainText("Schritt 1 von 2");
  await newVehicle(page);
  await expect(page.getByTestId("next-step-position")).toContainText("Schritt 2 von 2");
  await page.getByTestId("position-skip").tap();
  await expect(page.getByTestId("next-step-position")).toHaveCount(0);
  await expect(page.getByTestId("tab-vehicle")).not.toHaveClass(/attention/);
});

test("the decision is remembered per collection and not asked again after a reload", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-07");
  const page = await join(browser, c.join_path);
  await newVehicle(page);
  await expect(page.getByTestId("next-step-position")).toBeVisible();
  // Before an answer a reload asks again.
  await page.reload();
  await expect(page.getByTestId("next-step-position")).toBeVisible();
  await page.getByTestId("position-skip").tap();
  expect(await page.evaluate((key) => localStorage.getItem(key), `pasago-position-${c.token}`)).toBe("skipped");
  await page.reload();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await expect(page.getByTestId("vehicle")).toContainText("Rote Raben");
  await expect(page.getByTestId("next-step-position")).toHaveCount(0);
});

test("blocked GPS shows what to do and lets the participant retry or skip", async ({ request, browser }) => {
  const c = await collection(request, "2027-11-08");
  // No geolocation permission: the browser answers "denied".
  const page = await join(browser, c.join_path);
  await newVehicle(page);
  await page.getByTestId("position-yes").tap();
  await expect(page.getByTestId("position-step-error")).toContainText("Position blockiert");
  await shot(page, "step-error-390x844");
  await expect(page.getByTestId("next-step-position")).toBeVisible();
  await expect(page.getByTestId("position-yes")).toContainText("Nochmals versuchen");
  await page.getByTestId("position-yes").tap();
  await expect(page.getByTestId("position-step-error")).toContainText("Position blockiert");
  expect(await page.evaluate((key) => localStorage.getItem(key), `pasago-position-${c.token}`)).toBeNull();
  await page.getByTestId("position-skip").tap();
  await expect(page.getByTestId("next-step-claim")).toBeVisible();
});

for (const [width, height] of [
  [390, 844],
  [360, 640],
] as const) {
  test(`the position step keeps 40 % of the map at ${width}x${height}`, async ({ request, browser }) => {
    test.setTimeout(90_000);
    const c = await collection(request, `2027-12-${width % 28}`);
    const page = await join(browser, c.join_path, { viewport: { width, height }, geolocation: true });
    await newVehicle(page);
    await expect(page.getByTestId("next-step-position")).toBeVisible();
    expect(await mapShare(page), "position step").toBeGreaterThanOrEqual(0.4);
    await shot(page, `step-${width}x${height}`);
    // Both buttons are reachable inside the sheet.
    await expect(page.getByTestId("position-yes")).toBeInViewport();
    await expect(page.getByTestId("position-skip")).toBeInViewport();
    await page.getByTestId("position-yes").tap();
    await expect(page.getByTestId("next-step-claim")).toBeVisible();
    expect(await mapShare(page), "area step").toBeGreaterThanOrEqual(0.4);
  });
}
