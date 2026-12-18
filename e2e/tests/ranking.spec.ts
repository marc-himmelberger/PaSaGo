import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { openMenu, skipPositionStep } from "../helpers";

test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

test("the overflow menu ranks all areas by progress with their claiming vehicles (FR-20)", async ({
  request,
  browser,
}) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer die Rangliste" } })
  ).json();
  for (const [name, w, e] of [
    ["Nord", 7.9998, 8.0006],
    ["Süd", 8.0006, 8.004],
  ] as const) {
    await request.post(`/api/admin/layouts/${layout.id}/areas`, {
      headers: AUTH,
      data: { name, polygon: [[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]] },
    });
  }
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-15" } })
  ).json();

  const context = await browser.newContext({ baseURL: DEMO_URL });
  const page = await context.newPage();
  await page.goto(collection.join_path);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("vehicles")).toBeVisible();

  // The main screen has no ranking; it is only behind the menu.
  await expect(page.getByTestId("ranking")).toHaveCount(0);
  await expect(page.getByTestId("overflow-menu")).toHaveCount(0);

  // Anna's vehicle claims Nord; Süd stays unclaimed.
  await page.getByTestId("new-vehicle").click();
  await page.getByTestId("team-name").fill("Rote Raben");
  await page.getByTestId("icon-owl").click();
  await page.getByRole("button", { name: "Anlegen" }).click();
  await expect(page.getByTestId("vehicle").filter({ hasText: "Rote Raben" })).toHaveCount(1);
  await skipPositionStep(page);
  await page.getByTestId("claim-area").filter({ hasText: "Nord" }).getByTestId("claim-button").click();

  // Collect every piece of Süd through the operation log, as a tap would.
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${collection.token}`);
  const headers = { "X-Session": session! };
  const view = await (await request.get(`/api/collections/${collection.token}`, { headers })).json();
  const sued = view.areas.find((a: { name: string }) => a.name === "Süd").id;
  const pieces = await (await request.get(`/api/collections/${collection.token}/pieces`, { headers })).json();
  const targets = pieces.features
    .filter((f: { properties: { area_id: number | null } }) => f.properties.area_id === sued)
    .map((f: { properties: { way: number; index: number } }) => ({ way: f.properties.way, index: f.properties.index }));
  expect(targets.length).toBeGreaterThan(0);
  const marked = await request.post(`/api/collections/${collection.token}/operations`, {
    headers,
    data: { id: "mark-sued-for-ranking", type: "mark_collected", pieces: targets },
  });
  expect(marked.ok()).toBeTruthy();

  await openMenu(page, "ranking");
  const rows = page.getByTestId("ranking-row");
  await expect(rows).toHaveCount(2);
  // The completed area comes first, without a vehicle; the claimed, unfinished one second.
  await expect(rows.nth(0)).toHaveAttribute("data-area", "Süd");
  await expect(rows.nth(0).getByTestId("ranking-percent")).toHaveText("100 %");
  await expect(rows.nth(0).getByTestId("ranking-vehicles")).toHaveText("");
  await expect(rows.nth(1)).toHaveAttribute("data-area", "Nord");
  await expect(rows.nth(1).getByTestId("ranking-vehicles")).toContainText("Rote Raben");
  await expect(rows.nth(1).locator("[data-icon=owl]")).toHaveCount(1);

  // Closing the sheet leaves the main screen without a ranking.
  await page.getByTestId("sheet-close").click();
  await expect(page.getByTestId("ranking")).toHaveCount(0);
});
