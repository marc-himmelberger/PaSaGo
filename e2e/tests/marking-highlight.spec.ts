import { expect, test, type APIRequestContext, type Locator, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { chooseTool, openTab, quiet, readPad, screenOf, sheetSettled } from "../helpers";

// The yellow highlight shows exactly what the marking will cover (the map element carries the highlighted
// pieces in data-highlight and the collected ones in data-collected): in "Abschnitte" only the pieces under
// the finger, in "Ganze Strasse" the whole street once the finger rests on it, and nothing when the touch
// turns out to be a pan.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

async function setup(request: APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Gelb ${day}` } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Alles", polygon: [[7.999, 46.999], [8.004, 46.999], [8.004, 47.002], [7.999, 47.002]] },
  });
  return (await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })
  ).json()) as { token: string; join_path: string };
}

async function joined(request: APIRequestContext, page: Page, c: { token: string; join_path: string }) {
  await page.goto(c.join_path);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await openTab(page, "tools");
  await readPad(page);
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${c.token}`);
  const view = await (await request.get(`/api/collections/${c.token}`, { headers: { "X-Session": session! } })).json();
  return view.collection_point as { lon: number; lat: number };
}

const keys = async (map: Locator, name: "highlight" | "collected") => ((await map.getAttribute(`data-${name}`)) ?? "").split(",").filter(Boolean);

/** Waits until the highlight has stopped changing (the preview is debounced) and returns it. */
async function settledHighlight(map: Locator) {
  let last = await keys(map, "highlight");
  for (let i = 0; i < 20; i++) {
    await new Promise((r) => setTimeout(r, 200));
    const now = await keys(map, "highlight");
    if (now.length > 0 && now.join() === last.join()) return now;
    last = now;
  }
  return last;
}

async function ready(page: Page, tool: "tap" | "drag") {
  await chooseTool(page, tool);
  if ((await page.getByTestId("sheet").getAttribute("data-snap")) !== "peek") await page.getByTestId("tab-tools").click();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await sheetSettled(page);
  await readPad(page);
}

test("Abschnitte: only the pieces under the finger are yellow, and exactly those turn green", async ({ request, page }) => {
  test.setTimeout(120_000);
  const c = await setup(request, "2027-11-01");
  const center = await joined(request, page, c);
  await ready(page, "drag");
  const map = page.getByTestId("map");

  const from = screenOf(page, center, 8.0, 47.00025);
  const to = screenOf(page, center, 8.0, 47.0006);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await page.mouse.move(to.x, to.y, { steps: 4 });
  const yellow = await settledHighlight(map);
  expect(yellow.length, "something is highlighted while dragging").toBeGreaterThan(0);
  expect(yellow.length, "not the whole street (Hauptstrasse has more pieces)").toBeLessThan(8);
  await page.mouse.up();

  await expect(page.getByTestId("mark-feedback")).toContainText("(Abschnitte) markiert");
  await expect.poll(async () => (await keys(map, "collected")).join()).not.toBe("");
  expect((await keys(map, "collected")).sort()).toEqual([...yellow].sort());
  await expect.poll(async () => (await keys(map, "highlight")).length).toBe(0);
});

test("Ganze Strasse: a resting finger highlights the whole street, which is what a tap marks", async ({ request, page }) => {
  test.setTimeout(120_000);
  const c = await setup(request, "2027-11-02");
  const center = await joined(request, page, c);
  await ready(page, "tap");
  const map = page.getByTestId("map");

  const on = screenOf(page, center, 8.0, 47.0004);
  await page.mouse.move(on.x, on.y);
  await page.mouse.down();
  await expect.poll(async () => (await keys(map, "highlight")).length, { timeout: 5_000 }).toBeGreaterThan(8);
  const yellow = await keys(map, "highlight");
  await page.mouse.up();
  await expect(page.getByTestId("mark-feedback")).toContainText("Hauptstrasse markiert");
  await expect.poll(async () => (await keys(map, "collected")).length).toBe(yellow.length);
  expect((await keys(map, "collected")).sort()).toEqual([...yellow].sort());
});

test("Ganze Strasse: a touch that turns into a pan highlights nothing and marks nothing", async ({ request, page }) => {
  test.setTimeout(120_000);
  const c = await setup(request, "2027-11-03");
  const center = await joined(request, page, c);
  await ready(page, "tap");
  const map = page.getByTestId("map");

  // Quick drag that starts on the street: no moment with a highlight.
  const on = screenOf(page, center, 8.0, 47.0004);
  await page.mouse.move(on.x, on.y);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) {
    await page.mouse.move(on.x + i * 12, on.y, {});
    expect(await keys(map, "highlight"), `step ${i}`).toEqual([]);
  }
  await quiet(page, 400); // a negative assertion: a late answer must not light anything up
  expect(await keys(map, "highlight")).toEqual([]);
  await page.mouse.up();
  await quiet(page, 600);
  expect(await keys(map, "highlight")).toEqual([]);
  expect(await keys(map, "collected")).toEqual([]);

  // Resting first (the street lights up), then moving away: the highlight goes, nothing is marked.
  // The quick drag above panned the map: pan it back (the same drag the other way), so the street is where it was.
  await page.mouse.move(on.x + 96, on.y);
  await page.mouse.down();
  await page.mouse.move(on.x, on.y, { steps: 8 });
  await page.mouse.up();
  await quiet(page, 600);
  expect(await keys(map, "highlight")).toEqual([]);
  const again = screenOf(page, center, 8.0, 47.0004);
  await page.mouse.move(again.x, again.y);
  await page.mouse.down();
  await expect.poll(async () => (await keys(map, "highlight")).length, { timeout: 5_000 }).toBeGreaterThan(0);
  await page.mouse.move(again.x + 80, again.y + 10, { steps: 6 });
  await expect.poll(async () => (await keys(map, "highlight")).length).toBe(0);
  await page.mouse.up();
  await quiet(page, 600);
  expect(await keys(map, "collected")).toEqual([]);
  await expect(page.getByTestId("mark-feedback")).toHaveCount(0);
});
