import { expect, test, type Page } from "@playwright/test";
import { login } from "../admin-helpers";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { chooseTool, closeMenu, openMenu, readPad, screenOf, showOnMap } from "../helpers";

test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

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
    await readPad(page);
    await expect(page.getByTestId("overall-progress")).toBeVisible();
    return page;
  }
  const anna = await window("Anna");
  const ben = await window("Ben");
  const collected = async (page: Page) => Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));

  const session = await anna.evaluate((key) => localStorage.getItem(key), `pasago-session-${collection.token}`);
  const view = await (
    await request.get(`/api/collections/${collection.token}`, { headers: { "X-Session": session! } })
  ).json();
  const center = view.collection_point as { lon: number; lat: number };

  // Nothing done yet: both histories are empty.
  await openMenu(anna, "history");
  await expect(anna.getByTestId("history-empty")).toBeVisible();
  await closeMenu(anna);

  await chooseTool(anna, "tap");
  // Anna taps Hauptstrasse; it appears in her history, not in Ben's.
  const tap = screenOf(anna, center, 8.0, 47.0004);
  await anna.mouse.click(tap.x, tap.y);
  await expect(anna.getByTestId("mark-feedback")).toContainText("Hauptstrasse markiert");
  await openMenu(anna, "history");
  await expect(anna.getByTestId("history-entry")).toHaveCount(1);
  await expect(anna.getByTestId("history-entry")).toContainText("Hauptstrasse");
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBeGreaterThan(99);
  await openMenu(ben, "history");
  await expect(ben.getByTestId("history-empty")).toBeVisible();
  await closeMenu(ben);

  // The entry names the street and its length, never piece numbers. "Auf der Karte zeigen" closes
  // the page, outlines the street on the big map, fits the view to it and closes with one tap.
  await expect(anna.getByTestId("history-streets")).toHaveText("Hauptstrasse, 100 m");
  await expect(anna.getByTestId("history-entry")).not.toContainText("Stück");
  await showOnMap(anna, "Hauptstrasse, 100 m");
  await openMenu(anna, "history");
  await anna.getByTestId("undo").click();
  await expect(anna.getByTestId("history-entry")).toHaveAttribute("data-undone", "true");
  await expect(anna.getByTestId("undo-feedback")).toContainText("Rückgängig gemacht: 10 Stücke");
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBe(0);
  await expect(anna.getByTestId("history-outcome")).toContainText("Rückgängig gemacht");
  // An undone entry can still be shown on the map.
  await showOnMap(anna, "Hauptstrasse, 100 m");
  await openMenu(anna, "history");
  await closeMenu(anna);

  // The history survives a reload of the page (rebuilt from the log).
  await anna.reload();
  await openMenu(anna, "history");
  await expect(anna.getByTestId("history-entry")).toHaveCount(1);
  await expect(anna.getByTestId("history-entry")).toHaveAttribute("data-undone", "true");
  await closeMenu(anna);

  // Mark again so the history has an undoable entry when the collection closes.
  await expect(anna.getByTestId("map")).toHaveAttribute("data-ready", "true");
    await readPad(anna);
  await expect(anna.getByTestId("map")).toHaveAttribute("data-pieces", /^[1-9]/);
  await chooseTool(anna, "tap");
  const again = screenOf(anna, center, 8.0, 47.0004);
  // The street data may still be loading after the reload: tapping again is harmless.
  await expect(async () => {
    await anna.mouse.click(again.x, again.y);
    await expect(anna.getByTestId("mark-feedback")).toBeVisible({ timeout: 2_000 });
  }).toPass({ timeout: 20_000 });
  await openMenu(anna, "history");
  await expect(anna.getByTestId("history-entry")).toHaveCount(2);
  await closeMenu(anna);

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
  await openMenu(anna, "history");
  await expect(anna.getByTestId("undo")).toHaveCount(0);
  await showOnMap(anna, "Hauptstrasse, 100 m");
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

test("on a phone the history shows an action on the map and leaves the map visible", async ({ request, browser }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer den Verlauf am Handy" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-17" } })
  ).json();
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport: { width: 360, height: 640 }, hasTouch: true });
  const page = await context.newPage();
  await page.goto(collection.join_path);
  await page.getByTestId("nickname").fill("Dora");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-pieces", /^[1-9]/);
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${collection.token}`);
  const marked = await request.post(`/api/collections/${collection.token}/operations`, {
    headers: { "X-Session": session! },
    data: { id: "phone-mark", type: "mark_collected", pieces: [2, 3, 4].map((index) => ({ way: 1001, index })) },
  });
  expect(marked.ok()).toBeTruthy();
  await openMenu(page, "history");
  await expect(page.getByTestId("history-streets")).toHaveText("Hauptstrasse, 30 m");
  await showOnMap(page, "Hauptstrasse, 30 m");
});

test("Escape closes the focus, returns to the history page at the same scroll position and outlines the entry without motion", async ({ request, browser }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer die Rueckkehr" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-18" } })
  ).json();
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport: { width: 360, height: 640 }, hasTouch: true, reducedMotion: "reduce" });
  const page = await context.newPage();
  await page.goto(collection.join_path);
  await page.getByTestId("nickname").fill("Emil");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-pieces", /^[1-9]/);
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${collection.token}`);
  for (let i = 0; i < 8; i++) {
    const marked = await request.post(`/api/collections/${collection.token}/operations`, {
      headers: { "X-Session": session! },
      data: { id: `many-${i}`, type: "mark_collected", pieces: [{ way: 1001, index: i }] },
    });
    expect(marked.ok()).toBeTruthy();
  }
  await openMenu(page, "history");
  await expect(page.getByTestId("history-entry")).toHaveCount(8);
  const body = page.getByTestId("sheet-history").locator(".body");
  await body.evaluate((el) => (el.scrollTop = el.scrollHeight));
  const scrolled = await body.evaluate((el) => el.scrollTop);
  expect(scrolled).toBeGreaterThan(0);
  const last = page.getByTestId("history-entry").last();
  await last.getByTestId("history-open").click();
  await expect(page.getByTestId("history-focus")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("history-focus")).toHaveCount(0);
  await expect(page.getByTestId("sheet-history")).toBeVisible();
  await expect(last).toHaveAttribute("data-flash", "true");
  expect(await body.evaluate((el) => el.scrollTop)).toBe(scrolled);
  // Reduced motion: an outline instead of a fade.
  expect(await last.evaluate((el) => getComputedStyle(el).animationName)).toBe("none");
  expect(await last.evaluate((el) => getComputedStyle(el).boxShadow)).not.toBe("none");
  await expect(last).toHaveAttribute("data-flash", "false", { timeout: 5000 });
  await context.close();
});
