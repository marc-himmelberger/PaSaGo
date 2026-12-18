import { expect, test, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { openTab, readPad, screenOf } from "../helpers";

// Round 4 of the participant phone UI: the selection bar works with the sheet closed, streets
// are named and a tap far from every street marks nothing. Real touch emulation.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

/** A collection in the fictional Musterhausen: Hauptstrasse (1001), Kurzgasse (1002), Mittelweg (1003). */
async function collectionWithStreets(request: APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Runde 4 ${day}` } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Alles", polygon: [[7.999, 46.999], [8.004, 46.999], [8.004, 47.002], [7.999, 47.002]] },
  });
  return (await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })
  ).json()) as { token: string; join_path: string };
}

async function phone(browser: Browser, joinPath: string, viewport = { width: 390, height: 844 }) {
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  const page = await context.newPage();
  await page.goto(joinPath);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).tap();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await readPad(page);
  return page;
}

async function centerOf(request: APIRequestContext, page: Page, token: string) {
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${token}`);
  const view = await (await request.get(`/api/collections/${token}`, { headers: { "X-Session": session! } })).json();
  return view.collection_point as { lon: number; lat: number };
}

const collected = async (page: Page) => Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));

test("the multi-street selection is confirmed with the sheet closed (US 27, FR-24)", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collectionWithStreets(request, "2027-07-01");
  const page = await phone(browser, c.join_path);
  const center = await centerOf(request, page, c.token);

  await openTab(page, "tools");
  await page.getByTestId("tool-tap").check();
  await page.getByTestId("multi-toggle").check();
  await page.getByTestId("tab-tools").tap(); // the active tab again closes the sheet
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await expect(page.getByTestId("selection")).toHaveCount(0); // no bar while nothing is selected
  await page.waitForTimeout(500); // the sheet eases down

  const haupt = screenOf(page, center, 8.0, 47.0008);
  const mittel = screenOf(page, center, 8.0007905, 47.00012);
  await page.touchscreen.tap(haupt.x, haupt.y);
  await page.touchscreen.tap(mittel.x, mittel.y);
  await expect(page.getByTestId("selection")).toHaveAttribute("data-count", "2");
  expect(await collected(page)).toBe(0);

  // Playwright refuses to tap an inert element: this is the check that the bar is active.
  await page.getByTestId("selection-confirm").tap();
  await expect(page.getByTestId("mark-feedback")).toContainText("2 Strassen markiert");
  await expect.poll(() => collected(page), { timeout: 10_000 }).toBeGreaterThan(50);

  // Verwerfen works the same way.
  await page.waitForTimeout(500);
  await page.touchscreen.tap(haupt.x, haupt.y);
  await expect(page.getByTestId("selection")).toHaveAttribute("data-count", "1");
  await page.getByTestId("selection-clear").tap();
  await expect(page.getByTestId("selection")).toHaveCount(0);
});

test("the tapped street is named, the nearest street wins and a tap far from any street marks nothing", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collectionWithStreets(request, "2027-07-02");
  const page = await phone(browser, c.join_path);
  const center = await centerOf(request, page, c.token);
  await openTab(page, "tools");
  await page.getByTestId("tool-tap").check();
  await page.getByTestId("tab-tools").tap();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await page.waitForTimeout(500); // the sheet eases down

  // Far from every street (33 px west of Hauptstrasse): nothing is marked, and the page says so.
  const away = screenOf(page, center, 7.9993, 47.0008);
  await page.touchscreen.tap(away.x, away.y);
  await expect(page.getByTestId("no-street")).toContainText("Keine Strasse getroffen");
  await expect(page.getByTestId("street-chip")).toHaveCount(0);
  expect(await collected(page)).toBe(0);

  // Between Hauptstrasse and Kurzgasse, 3 px from Kurzgasse: the nearest street, not the first.
  const near = screenOf(page, center, 8.0003953, 47.00008);
  await page.touchscreen.tap(near.x - 3, near.y);
  await expect(page.getByTestId("street-chip")).toHaveText("Kurzgasse");
  await expect(page.getByTestId("mark-feedback")).toContainText("Kurzgasse markiert");

  // Marking the same street again changes nothing: the page says so and offers no Rückgängig.
  await page.waitForTimeout(500);
  await page.touchscreen.tap(near.x - 3, near.y);
  await expect(page.getByTestId("mark-noop")).toContainText("nichts geändert");
  await expect(page.getByTestId("toast-action")).toHaveCount(0);
});

for (const [width, height, minMap] of [
  [360, 640, 0.4],
  [667, 375, 0.4],
  [844, 390, 0.4],
] as const) {
  test(`first use at ${width}x${height}: the map stays visible and the main button is reachable`, async ({ request, browser }) => {
    test.setTimeout(120_000);
    const c = await collectionWithStreets(request, `2027-08-${String(width % 28).padStart(2, "0")}`);
    const page = await phone(browser, c.join_path, { width, height });
    await page.waitForTimeout(600); // the sheet eases open
    const box = async (id: string) => (await page.getByTestId(id).boundingBox())!;
    const [hud, sheet, run, map] = [await box("hud"), await box("sheet"), await box("run"), await box("map")];
    // Free map: not under the top bar, the sheet or the action bar (a column at the left on wide screens).
    const wide = sheet.width < width - 1;
    const freeW = wide ? width - sheet.width : width;
    const freeH = wide ? height - hud.height : sheet.y - (hud.y + hud.height);
    expect((freeW * freeH) / (map.width * map.height), "visible share of the map").toBeGreaterThanOrEqual(minMap);
    // The primary action is never cut off by the screen or the action bar: it can be scrolled to and tapped.
    const button = page.getByTestId("new-vehicle");
    await button.scrollIntoViewIfNeeded();
    const b = (await button.boundingBox())!;
    expect(b.y).toBeGreaterThanOrEqual(sheet.y);
    expect(b.y + b.height).toBeLessThanOrEqual(run.y + 0.5);
    await button.tap();
    await expect(page.getByTestId("team-name")).toBeVisible();
    await page.getByTestId("team-name").fill("Rote Raben mit einem sehr langen Teamnamen");
    const create = page.getByRole("button", { name: "Anlegen" });
    await create.scrollIntoViewIfNeeded();
    const cb = (await create.boundingBox())!;
    expect(cb.y + cb.height).toBeLessThanOrEqual(run.y + 0.5);
    await create.tap();
    await expect(page.getByTestId("tab-vehicle")).toContainText("Rote Raben");
  });
}

test("assets are compressed, tile ranges are not, and the join form loads neither admin code nor the map (NFR-1)", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collectionWithStreets(request, "2027-07-03");
  const context = await browser.newContext({ baseURL: DEMO_URL });
  const page = await context.newPage();
  const loaded: { url: string; encoding: string | undefined; status: number }[] = [];
  page.on("response", (r) => loaded.push({ url: r.url(), encoding: r.headers()["content-encoding"], status: r.status() }));
  await page.goto(c.join_path);
  await expect(page.getByTestId("nickname")).toBeVisible();
  expect(loaded.some((r) => /\/Admin-/.test(r.url)), "admin chunk").toBe(false);
  expect(loaded.some((r) => /qr/i.test(r.url)), "QR code").toBe(false);
  const scripts = loaded.filter((r) => r.url.endsWith(".js"));
  expect(scripts.length).toBeGreaterThan(0);
  for (const r of scripts) expect(r.encoding, r.url).toMatch(/br|gzip/);
  expect(loaded.find((r) => r.url.endsWith(`/api/join/${c.token}`))?.encoding).toMatch(/br|gzip/);

  // After joining: MapLibre and the WASM are there and compressed as well.
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  expect(loaded.find((r) => r.url.endsWith(".wasm"))?.encoding).toMatch(/br|gzip/);
  expect(loaded.some((r) => /maplibre-gl-.*\.js$/.test(r.url))).toBe(true);

  // PMTiles reads byte ranges: those answers are partial and untouched.
  const config = await (await request.get("/api/config")).json();
  const ranged = await request.get(config.tiles_url, { headers: { Range: "bytes=0-126", "Accept-Encoding": "br, gzip" } });
  expect(ranged.status()).toBe(206);
  expect(ranged.headers()["content-encoding"]).toBeUndefined();
  expect(ranged.headers()["content-range"]).toMatch(/^bytes 0-126\//);
});
