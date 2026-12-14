import { expect, test, type Page } from "@playwright/test";
import { login } from "../admin-helpers";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";

test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const ZOOM = 15; // the zoom the collection map opens with

/** Screen position (Web Mercator, 512 px tiles) of a point, relative to the map center. */
function screenOf(page: Page, center: { lon: number; lat: number }, lon: number, lat: number) {
  const size = 512 * 2 ** ZOOM;
  const x = (l: number) => ((l + 180) / 360) * size;
  const y = (b: number) => {
    const s = Math.sin((b * Math.PI) / 180);
    return (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * size;
  };
  const viewport = page.viewportSize()!;
  return {
    x: viewport.width / 2 + x(lon) - x(center.lon),
    y: viewport.height / 2 + y(lat) - y(center.lat),
  };
}

test("the history lists own actions, undoes them for everyone, is read-only after closing and feeds the admin action log (FR-33 to FR-36)", async ({
  request,
  browser,
}) => {
  test.setTimeout(120_000);
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer den Verlauf" } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Nord", polygon: [[7.9998, 46.999], [8.0006, 46.999], [8.0006, 47.002], [7.9998, 47.002]] },
  });
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-15" } })
  ).json();

  async function window(nickname: string) {
    const context = await browser.newContext({ baseURL: DEMO_URL });
    const page = await context.newPage();
    await page.goto(collection.join_path);
    await page.getByTestId("nickname").fill(nickname);
    await page.getByRole("button", { name: "Beitreten" }).click();
    await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
    await expect(page.getByTestId("overall-progress")).toBeVisible();
    return page;
  }
  const anna = await window("Anna");
  const ben = await window("Ben");
  const collected = async (page: Page) => Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));

  const session = await anna.evaluate((key) => sessionStorage.getItem(key), `pasago-session-${collection.token}`);
  const view = await (
    await request.get(`/api/collections/${collection.token}`, { headers: { "X-Session": session! } })
  ).json();
  const center = view.collection_point as { lon: number; lat: number };

  // Nothing done yet: both histories are empty.
  await expect(anna.getByTestId("history-empty")).toBeVisible();

  // Anna taps Hauptstrasse; it appears in her history, not in Ben's.
  const tap = screenOf(anna, center, 8.0, 47.0004);
  await anna.mouse.click(tap.x, tap.y);
  await expect(anna.getByTestId("history-entry")).toHaveCount(1);
  await expect(anna.getByTestId("history-entry")).toContainText("Hauptstrasse");
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBeGreaterThan(99);
  await expect(ben.getByTestId("history-empty")).toBeVisible();

  // Opening the entry shows the pieces; undoing reopens them for everyone.
  await anna.getByTestId("history-open").click();
  await expect(anna.getByTestId("history-detail")).toBeVisible();
  await anna.getByTestId("undo").click();
  await expect(anna.getByTestId("history-entry")).toHaveAttribute("data-undone", "true");
  await expect(anna.getByTestId("undo-feedback")).toContainText("Rückgängig gemacht: 10 Stücke");
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBe(0);
  await expect(anna.getByTestId("history-outcome")).toContainText("Rückgängig gemacht");

  // The history survives a reload of the page (rebuilt from the log).
  await anna.reload();
  await expect(anna.getByTestId("history-entry")).toHaveCount(1);
  await expect(anna.getByTestId("history-entry")).toHaveAttribute("data-undone", "true");

  // Mark again so the history has an undoable entry when the collection closes.
  await expect(anna.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await expect(anna.getByTestId("map")).toHaveAttribute("data-pieces", /^[1-9]/);
  const again = screenOf(anna, center, 8.0, 47.0004);
  // The street data may still be loading after the reload: tapping again is harmless.
  await expect(async () => {
    await anna.mouse.click(again.x, again.y);
    await expect(anna.getByTestId("history-entry")).toHaveCount(2, { timeout: 2_000 });
  }).toPass({ timeout: 20_000 });

  // The admin sees every action with nickname and time.
  const all = await (await request.get(`/api/admin/collections/${collection.id}/actions`, { headers: AUTH })).json();
  // Taps that changed nothing (repeated taps) are logged too; leave them out here.
  const log = all.filter((r: { changed: number }) => r.changed > 0);
  expect(log.map((r: { type: string; nickname: string }) => [r.nickname, r.type])).toEqual([
    ["Anna", "mark_collected"],
    ["Anna", "undo"],
    ["Anna", "mark_collected"],
  ]);
  expect(log[0].time).toBeGreaterThan(1_700_000_000);

  // After closing, the history is still listed but cannot be changed.
  await request.post(`/api/admin/collections/${collection.id}/close`, { headers: AUTH });
  await expect(anna.getByTestId("closed-banner")).toBeVisible({ timeout: 10_000 });
  await anna.getByTestId("history-open").first().click();
  await expect(anna.getByTestId("history-detail")).toBeVisible();
  await expect(anna.getByTestId("undo")).toHaveCount(0);
  const refused = await request.post(`/api/collections/${collection.token}/operations`, {
    headers: { "X-Session": session! },
    data: { id: "late-undo", type: "undo", target: "x" },
  });
  expect(refused.status()).toBe(403);
});

test("the admin page shows the action log of a collection", async ({ page, request }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer den Aktionslog" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-16" } })
  ).json();
  const joined = await (
    await request.post(`/api/join/${collection.token}`, { data: { nickname: "Carl" } })
  ).json();
  await request.post(`/api/collections/${collection.token}/operations`, {
    headers: { "X-Session": joined.session },
    data: { id: "v1", type: "create_vehicle", team_name: "Raben", icon: "owl" },
  });

  await login(page);
  // The action log is reachable from the overview of the collection.
  await page.goto(`/#admin/sammlung/${collection.id}`);
  const overview = page.getByTestId("collection-overview");
  await overview.getByTestId("action-log-toggle").click();
  await expect(overview.getByTestId("action-log-row")).toHaveCount(1);
  await expect(overview.getByTestId("action-log-row")).toContainText("Carl");
  await expect(overview.getByTestId("action-log-row")).toContainText("Fahrzeug angelegt");
});
