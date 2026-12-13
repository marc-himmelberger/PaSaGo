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

test("tapping a street marks it for everyone and the progress bars follow (FR-16 to FR-18, FR-24)", async ({
  request,
  browser,
}) => {
  test.setTimeout(120_000);
  // Nord: Hauptstrasse (way 1001) and Kurzgasse (1002); Süd: Mittelweg (1003) and further east.
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein zum Markieren" } })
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
  // Kurzgasse piece 0 is a border piece: the west half belongs to Nord, the east half to Süd.
  await request.put(`/api/admin/layouts/${layout.id}/pieces/1002/0/halves`, {
    headers: AUTH,
    data: { left: areaIds[0], right: areaIds[1] },
  });
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-14" } })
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

  const session = await anna.evaluate((key) => sessionStorage.getItem(key), `pasago-session-${collection.token}`);
  const view = await (
    await request.get(`/api/collections/${collection.token}`, { headers: { "X-Session": session! } })
  ).json();
  const center = view.collection_point as { lon: number; lat: number };
  const measures = async (page: Page, testid: string, nth = 0) => {
    const bar = page.getByTestId(testid).nth(nth);
    return {
      controlled: Number(await bar.getAttribute("data-controlled-m")),
      collected: Number(await bar.getAttribute("data-collected-m")),
      open: Number(await bar.getAttribute("data-open-m")),
    };
  };

  // Everything starts open; the overall bar and one bar per area are there.
  const start = await measures(ben, "overall-progress");
  expect(start.collected).toBe(0);
  expect(start.controlled).toBe(0);
  expect(start.open).toBeGreaterThan(100);
  await expect(ben.getByTestId("area-progress")).toHaveCount(2);

  // Anna taps Hauptstrasse once; Ben sees the whole street collected without doing anything.
  const tapHaupt = screenOf(anna, center, 8.0, 47.0004);
  await anna.mouse.click(tapHaupt.x, tapHaupt.y);
  await expect(anna.getByTestId("mark-feedback")).toContainText("Hauptstrasse markiert");
  await expect
    .poll(async () => (await measures(ben, "overall-progress")).collected, { timeout: 10_000 })
    .toBeGreaterThan(99);
  const afterHaupt = await measures(ben, "overall-progress");
  expect(afterHaupt.collected).toBeLessThan(101);
  expect(afterHaupt.open + afterHaupt.collected).toBeCloseTo(start.open, 3);
  // Per area, by length: all of it counts for Nord, none for Süd.
  const nord = ben.getByTestId("area-progress").filter({ hasText: "Nord" });
  const sued = ben.getByTestId("area-progress").filter({ hasText: "Süd" });
  expect(Number(await nord.getByTestId("area-bar").getAttribute("data-collected-m"))).toBeCloseTo(afterHaupt.collected, 3);
  expect(Number(await sued.getByTestId("area-bar").getAttribute("data-collected-m"))).toBe(0);

  // Tapping the same street again (from the other window) changes nothing.
  const tapAgain = screenOf(ben, center, 8.0, 47.0006);
  await ben.mouse.click(tapAgain.x, tapAgain.y);
  await expect(ben.getByTestId("mark-feedback")).toContainText("Hauptstrasse markiert");
  await anna.waitForTimeout(500);
  expect((await measures(anna, "overall-progress")).collected).toBeCloseTo(afterHaupt.collected, 3);

  // Ben taps the east side of the border piece of Kurzgasse: only the half of Süd is marked.
  const tapBorder = screenOf(ben, center, 8.0003953, 47.00008);
  await ben.mouse.click(tapBorder.x + 6, tapBorder.y);
  await expect(ben.getByTestId("mark-feedback")).toContainText("Kurzgasse markiert");
  await expect
    .poll(async () => Number(await sued.getByTestId("area-bar").getAttribute("data-collected-m")), { timeout: 10_000 })
    .toBeGreaterThan(0);
  const border = await (
    await request.get(`/api/collections/${collection.token}/pieces`, { headers: { "X-Session": session! } })
  ).json();
  const piece = border.features.find(
    (f: { properties: { way: number; index: number } }) => f.properties.way === 1002 && f.properties.index === 0,
  ).properties;
  expect(piece.status).toBe("open");
  expect(piece.status_right).toBe("collected");

  // The state survives a reload (rebuilt from the log).
  const before = await measures(anna, "overall-progress");
  await anna.reload();
  await expect(anna.getByTestId("overall-progress")).toBeVisible();
  await expect.poll(async () => (await measures(anna, "overall-progress")).collected).toBeCloseTo(before.collected, 3);
});
