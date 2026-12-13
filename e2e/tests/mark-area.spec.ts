import { expect, test, type Page } from "@playwright/test";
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

test("marking a whole area asks how much is still open, marks the rest for everyone and is one undo (FR-25)", async ({
  request,
  browser,
}) => {
  test.setTimeout(120_000);
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Gebiete" } })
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
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-16" } })
  ).json();

  async function window(nickname: string) {
    const context = await browser.newContext({ baseURL: DEMO_URL });
    const page = await context.newPage();
    await page.goto(collection.join_path);
    await page.getByTestId("nickname").fill(nickname);
    await page.getByRole("button", { name: "Beitreten" }).click();
    await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
    await expect(page.getByTestId("map")).toHaveAttribute("data-pieces", /^[1-9]/);
    await expect(page.getByTestId("overall-progress")).toBeVisible();
    return page;
  }
  const anna = await window("Anna");
  const ben = await window("Ben");
  const session = await anna.evaluate((key) => sessionStorage.getItem(key), `pasago-session-${collection.token}`);
  const view = await (
    await request.get(`/api/collections/${collection.token}`, { headers: { "X-Session": session! } })
  ).json();
  const center = view.collection_point as { lon: number; lat: number };

  const area = (page: Page, name: string) => page.getByTestId("area-progress").filter({ hasText: name });
  const measure = async (page: Page, name: string, key: "collected" | "open" | "controlled") =>
    Number(await area(page, name).getByTestId("area-bar").getAttribute(`data-${key}-m`));

  // Anna collects Hauptstrasse by tap, so part of Nord is already done.
  const tap = screenOf(anna, center, 8.0, 47.0004);
  await anna.mouse.click(tap.x, tap.y);
  await expect.poll(() => measure(ben, "Nord", "collected"), { timeout: 10_000 }).toBeGreaterThan(99);
  const nordOpen = await measure(ben, "Nord", "open");
  const nordCollected = await measure(ben, "Nord", "collected");
  const sueOpen = await measure(ben, "Süd", "open");
  expect(nordOpen).toBeGreaterThan(0);

  // The dialog states the open share of Nord (by length) and nothing happens without confirmation.
  await area(anna, "Nord").getByTestId("mark-area").click();
  const open = anna.getByTestId("mark-area-open");
  const expected = Math.round((nordOpen / (nordOpen + nordCollected)) * 100);
  await expect(open).toHaveText(`${expected} % offen`);
  await anna.getByTestId("mark-area-cancel").click();
  await expect(anna.getByTestId("mark-area-dialog")).toHaveCount(0);
  expect(await measure(ben, "Nord", "open")).toBe(nordOpen);

  // Confirming collects everything open in Nord for everyone, and nothing in Süd.
  await area(anna, "Nord").getByTestId("mark-area").click();
  await anna.getByTestId("mark-area-confirm").click();
  await expect(anna.getByTestId("mark-feedback")).toContainText("Nord als gesammelt markiert");
  await expect.poll(() => measure(ben, "Nord", "open"), { timeout: 10_000 }).toBeCloseTo(0, 3);
  expect(await measure(ben, "Nord", "collected")).toBeCloseTo(nordOpen + nordCollected, 3);
  expect(await measure(ben, "Süd", "open")).toBeCloseTo(sueOpen, 3);

  // Nothing is left to do now.
  await area(anna, "Nord").getByTestId("mark-area").click();
  await expect(anna.getByTestId("mark-area-open")).toContainText("nichts mehr offen");
  await anna.getByTestId("mark-area-cancel").click();

  // One undo takes the whole area marking back (the tapped street stays collected).
  const entries = anna.getByTestId("history-entry");
  await expect(entries).toHaveCount(2);
  await expect(entries.first()).toContainText("Gebiet als gesammelt markiert");
  await entries.first().getByTestId("history-open").click();
  await anna.getByTestId("undo").click();
  await expect.poll(() => measure(ben, "Nord", "open"), { timeout: 10_000 }).toBeCloseTo(nordOpen, 3);
  expect(await measure(ben, "Nord", "collected")).toBeCloseTo(nordCollected, 3);
});
