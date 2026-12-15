import { expect, test, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { closeMenu, openMenu, openTab, readPad, screenOf, showOnMap } from "../helpers";

test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

test("range drag, multi-street selection and border halves (FR-23, FR-24)", async ({ request, browser }) => {
  test.setTimeout(120_000);
  // Nord: Hauptstrasse (way 1001, 10 pieces of 10 m) and Kurzgasse (1002); Süd: Mittelweg (1003).
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Zugverein Reichweite" } })
  ).json();
  const areaIds: number[] = [];
  for (const [name, w, e] of [
    ["Nord", 7.9998, 8.0006],
    ["Süd", 8.0006, 8.004],
  ] as const) {
    const area = await (
      await request.post(`/api/admin/layouts/${layout.id}/areas`, {
        headers: AUTH,
        data: { name, polygon: [[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]] },
      })
    ).json();
    areaIds.push(area.id);
  }
  await request.put(`/api/admin/layouts/${layout.id}/pieces/1002/0/halves`, {
    headers: AUTH,
    data: { left: areaIds[0], right: areaIds[1] },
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

  const session = await anna.evaluate((key) => localStorage.getItem(key), `pasago-session-${collection.token}`);
  const headers = { "X-Session": session! };
  const view = await (await request.get(`/api/collections/${collection.token}`, { headers })).json();
  const center = view.collection_point as { lon: number; lat: number };
  const collected = async (page: Page) =>
    Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));
  const halves = async (way: number, index: number) => {
    const pieces = await (await request.get(`/api/collections/${collection.token}/pieces`, { headers })).json();
    return pieces.features.find((f: { properties: { way: number; index: number } }) => f.properties.way === way && f.properties.index === index)
      .properties as { status: string; status_right: string };
  };

  // 1. Range: dragging from piece 2 to piece 6 of Hauptstrasse marks only those five pieces (50 m).
  await openTab(anna, "tools");
  await anna.getByTestId("tool-drag").check();
  const from = screenOf(anna, center, 8.0, 47.00025);
  const to = screenOf(anna, center, 8.0, 47.0006);
  await anna.mouse.move(from.x, from.y);
  await anna.mouse.down();
  await anna.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await anna.mouse.move(to.x, to.y, { steps: 4 });
  await anna.mouse.up();
  await expect(anna.getByTestId("mark-feedback")).toContainText("Hauptstrasse (Bereich) markiert");
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBeGreaterThan(49);
  expect(await collected(ben)).toBeLessThan(51);
  await openMenu(anna, "history");
  await expect(anna.getByTestId("history-entry")).toHaveCount(1);
  await expect(anna.getByTestId("history-streets")).toHaveText("Hauptstrasse, 50 m"); // the range, by street
  await showOnMap(anna, "Hauptstrasse, 50 m");
  await openTab(anna, "tools"); // showing it on the map folded the sheet

  // 2. Selection: Hauptstrasse (rest) and Mittelweg picked in a row, confirmed as one action.
  // The page ignores clicks for 400 ms after a drag (the click that follows the mouse button release).
  await anna.waitForTimeout(500);
  await anna.getByTestId("tool-tap").check();
  await anna.getByTestId("multi-toggle").check();
  const before = await collected(anna);
  const tapHaupt = screenOf(anna, center, 8.0, 47.0008);
  await anna.mouse.click(tapHaupt.x, tapHaupt.y);
  const tapMittel = screenOf(anna, center, 8.0007905, 47.00012);
  await anna.mouse.click(tapMittel.x, tapMittel.y);
  await expect(anna.getByTestId("selection")).toHaveAttribute("data-count", "2");
  await anna.waitForTimeout(500);
  expect(await collected(anna)).toBe(before); // nothing is marked before confirming
  await anna.getByTestId("selection-confirm").click();
  await expect(anna.getByTestId("mark-feedback")).toContainText("2 Strassen markiert");
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBeGreaterThan(before + 50);
  await openMenu(anna, "history");
  await expect(anna.getByTestId("history-entry")).toHaveCount(2); // one entry for the whole selection

  // Undoing the selection reverts both streets at once.
  const marked = await collected(anna);
  await expect(anna.getByTestId("history-streets").first()).toHaveText(/Hauptstrasse, \d+ m · Mittelweg, \d+ m/);
  await showOnMap(anna, /^Hauptstrasse, \d+ m · Mittelweg, \d+ m$/);
  await openMenu(anna, "history");
  await anna.getByTestId("undo").first().click();
  await closeMenu(anna);
  await expect.poll(() => collected(ben), { timeout: 10_000 }).toBeCloseTo(before, 0);
  expect(marked).toBeGreaterThan(before);
  await openTab(anna, "tools");
  await anna.getByTestId("multi-toggle").uncheck();

  // 3. Halves: Kurzgasse piece 0 is a border piece. One half alone, then both together.
  const east = screenOf(anna, center, 8.0003953, 47.00008);
  await anna.mouse.click(east.x + 2, east.y);
  await expect(anna.getByTestId("mark-feedback")).toContainText("Kurzgasse markiert");
  await expect.poll(async () => (await halves(1002, 0)).status_right, { timeout: 10_000 }).toBe("collected");
  expect((await halves(1002, 0)).status).toBe("open");
  await anna.getByTestId("both-halves-toggle").check();
  await anna.mouse.click(east.x - 2, east.y);
  await expect.poll(async () => (await halves(1002, 0)).status, { timeout: 10_000 }).toBe("collected");
  expect((await halves(1002, 0)).status_right).toBe("collected");
});

test("one drag across two streets marks the pieces under the finger on both (FR-24)", async ({ request, browser }) => {
  test.setTimeout(120_000);
  // Hauptstrasse (way 1001) and Kurzgasse (way 1002) run side by side, about 35 m apart, both in one area.
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Zugverein Quer" } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Alles", polygon: [[7.9998, 46.999], [8.004, 46.999], [8.004, 47.002], [7.9998, 47.002]] },
  });
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-16" } })
  ).json();
  const context = await browser.newContext({ baseURL: DEMO_URL });
  const page = await context.newPage();
  await page.goto(collection.join_path);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await readPad(page);
  await expect(page.getByTestId("overall-progress")).toBeVisible();
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${collection.token}`);
  const view = await (await request.get(`/api/collections/${collection.token}`, { headers: { "X-Session": session! } })).json();
  const center = view.collection_point as { lon: number; lat: number };

  // The map-side "Ziehen" button is gone: the mode is chosen in the Markieren tab only.
  await expect(page.getByTestId("map-tool-drag")).toHaveCount(0);
  await openTab(page, "tools");
  await expect(page.getByTestId("drag-banner")).toHaveCount(0);
  await page.getByTestId("tool-drag").check();
  await expect(page.getByText("mit zwei Fingern", { exact: false })).toBeVisible();

  // Up Hauptstrasse, across to Kurzgasse (between the streets the finger is on neither), up Kurzgasse.
  const path = [
    [8.0, 47.00002], [8.0, 47.0001], [8.0001, 47.0001], [8.0002, 47.0001], [8.0003, 47.0001], [8.0003953, 47.0001], [8.0003953, 47.00015],
  ];
  const points = path.map(([lon, lat]) => screenOf(page, center, lon, lat));
  await page.mouse.move(points[0].x, points[0].y);
  await page.mouse.down();
  for (const p of points.slice(1)) await page.mouse.move(p.x, p.y, { steps: 5 });
  await page.mouse.up();
  await expect(page.getByTestId("mark-feedback")).toContainText("2 Strassen (Bereich) markiert");
  await openMenu(page, "history");
  await expect(page.getByTestId("history-entry")).toHaveCount(1);
  await expect(page.getByTestId("history-streets")).toHaveText(/^Hauptstrasse, \d+ m · Kurzgasse, \d+ m$/);
  // Only the pieces under the finger: not the rest of either street.
  const total = Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));
  expect(total).toBeGreaterThan(15);
  expect(total).toBeLessThan(45);
});
