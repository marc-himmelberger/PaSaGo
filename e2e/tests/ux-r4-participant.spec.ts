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
  await page.getByTestId("multi-toggle").check();
  await page.getByTestId("tab-tools").tap(); // the active tab again closes the sheet
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await expect(page.getByTestId("selection")).toBeVisible();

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
  await expect(page.getByTestId("selection")).toHaveAttribute("data-count", "0");
});

test("the tapped street is named, the nearest street wins and a tap far from any street marks nothing", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collectionWithStreets(request, "2027-07-02");
  const page = await phone(browser, c.join_path);
  const center = await centerOf(request, page, c.token);
  await openTab(page, "tools");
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
});
