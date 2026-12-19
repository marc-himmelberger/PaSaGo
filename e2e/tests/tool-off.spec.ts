import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { chooseTool, openTab, quiet, readPad, screenOf, sheetSettled } from "../helpers";

// The marking tool: "Aus" is the default, so a tap or drag on the map never marks by accident.
// The participant chooses Antippen or Ziehen in the Markieren tab; Gebiete and Fahrzeug switch it off again.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

async function setup(request: APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Werkzeug ${day}` } })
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

const collected = async (page: Page) => Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));

test("the tool is Aus by default: a tap marks nothing; Antippen and Ziehen mark after choosing them", async ({ request, page }) => {
  test.setTimeout(120_000);
  const c = await setup(request, "2027-10-01");
  const center = await joined(request, page, c);
  await expect(page.getByTestId("tool-off")).toBeChecked();
  await expect(page.getByTestId("marking")).toContainText("Jetzt verschiebst du nur die Karte");

  // Sheet at peek so the map is free; a tap right on Hauptstrasse does nothing.
  await page.getByTestId("tab-tools").click();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await sheetSettled(page);
  await readPad(page);
  const on = screenOf(page, center, 8.0, 47.0004);
  await page.mouse.click(on.x, on.y);
  await quiet(page, 800); // a negative assertion: nothing must change
  await expect(page.getByTestId("mark-feedback")).toHaveCount(0);
  await expect(page.getByTestId("no-street")).toHaveCount(0);
  expect(await collected(page)).toBe(0);

  await chooseTool(page, "tap");
  await page.mouse.click(on.x, on.y);
  await expect(page.getByTestId("mark-feedback")).toContainText("Hauptstrasse markiert");
  await expect.poll(() => collected(page)).toBeGreaterThan(0);

  // Ziehen: a drag along Kurzgasse marks it as a range; a drag on Aus would only pan.
  await chooseTool(page, "drag");
  const a = screenOf(page, center, 8.0003953, 47.00002);
  const b = screenOf(page, center, 8.0003953, 47.00015);
  const before = await collected(page);
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move(b.x, b.y, { steps: 8 });
  await page.mouse.up();
  await expect(page.getByTestId("mark-feedback")).toContainText("(Abschnitte) markiert");
  await expect.poll(() => collected(page)).toBeGreaterThan(before);

  // Back to Aus: the same drag pans the map and marks nothing.
  await chooseTool(page, "off");
  const centre = async () => page.evaluate(() => document.querySelector('[data-testid="map"]')?.getAttribute("data-center") ?? "");
  const was = await collected(page);
  const c1 = screenOf(page, center, 8.001, 47.0004);
  await page.mouse.move(c1.x, c1.y);
  await page.mouse.down();
  await page.mouse.move(c1.x + 60, c1.y, { steps: 6 });
  await page.mouse.up();
  await quiet(page, 800); // a negative assertion: nothing must change
  expect(await collected(page)).toBe(was);
  void centre;
});

test("opening Gebiete or Fahrzeug switches the tool back to Aus", async ({ request, page }) => {
  test.setTimeout(120_000);
  const c = await setup(request, "2027-10-02");
  await joined(request, page, c);
  for (const tab of ["areas", "vehicle"] as const) {
    await openTab(page, "tools");
    await page.getByTestId("tool-tap").check();
    await expect(page.getByTestId("tool-tap")).toBeChecked();
    await openTab(page, tab);
    await openTab(page, "tools");
    await expect(page.getByTestId("tool-off")).toBeChecked();
  }
});
