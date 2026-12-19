import { expect, test, type APIRequestContext } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { login, pointOnBox, type Box } from "../admin-helpers";

// Fictional Kreuzdorf: Mellingerstrasse runs east-west (16 pieces on two ways), Bremgartenstrasse north-south.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const BOX: Box = { lonMin: 8.0, lonMax: 8.002, latMin: 47.0, latMax: 47.001 };

async function openLayout(page: import("@playwright/test").Page, request: APIRequestContext, name: string) {
  const list = async (): Promise<{ id: number; name: string }[]> =>
    (await request.get("/api/admin/municipalities", { headers: AUTH })).json();
  let m = (await list()).find((x) => x.name === "Kreuzdorf");
  if (!m) {
    await request.post("/api/admin/municipalities", { headers: AUTH, data: { osm_relation_id: 737373, name: "Kreuzdorf" } });
    m = (await list()).find((x) => x.name === "Kreuzdorf")!;
    await request.post(`/api/admin/municipalities/${m.id}/import`, { headers: AUTH });
  }
  const made = await (await request.post(`/api/admin/municipalities/${m.id}/layouts`, { headers: AUTH, data: { name } })).json();
  await login(page);
  await page.goto(`/#admin/gemeinde/${m.id}/aufteilung/${made.id}`);
  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");
  return map;
}

const keys = async (map: import("@playwright/test").Locator) =>
  ((await map.getAttribute("data-highlight")) ?? "").split(" ").filter(Boolean);
const zoom = async (map: import("@playwright/test").Locator) => Number(await map.getAttribute("data-zoom"));
/** The zoom once the camera has stopped moving. */
async function settled(page: import("@playwright/test").Page, map: import("@playwright/test").Locator) {
  let last = -1;
  for (let i = 0; i < 40; i++) {
    const z = await zoom(map);
    if (z === last) return z;
    last = z;
    await page.waitForTimeout(250);
  }
  return last;
}

test("a click selects a small piece, previous and next move along, zoom follows the selection, the whole street is orange", async ({ page, request }) => {
  const map = await openLayout(page, request, "Auswahl Schritte");
  await map.click({ position: await pointOnBox(map, BOX, 8.0016, 47.0005) });
  const first = await keys(map);
  expect(first).toHaveLength(1);

  await page.getByTestId("next-piece").click();
  const next = await keys(map);
  expect(next).toHaveLength(1);
  expect(next[0]).not.toBe(first[0]);
  await page.getByTestId("prev-piece").click();
  await page.getByTestId("prev-piece").click();
  const prev = await keys(map);
  expect(prev).toHaveLength(1);
  expect(prev[0]).not.toBe(first[0]);
  expect(prev[0]).not.toBe(next[0]);

  await page.getByRole("button", { name: "Zur Auswahl zoomen" }).click();
  const close = await settled(page, map);
  expect(close).toBeGreaterThan(18);

  await page.getByTestId("whole-street").click();
  await expect.poll(async () => (await keys(map)).length).toBe(16);
  await page.getByRole("button", { name: "Zur Auswahl zoomen" }).click();
  expect(await settled(page, map)).toBeLessThan(close - 1);
});

test("Ctrl adds a piece anywhere, Shift takes everything between along the streets, a double click takes the whole street", async ({ page, request }) => {
  const map = await openLayout(page, request, "Auswahl Tasten");
  const at = (lon: number, lat: number) => pointOnBox(map, BOX, lon, lat);

  await map.click({ position: await at(8.0016, 47.0005) });
  expect(await keys(map)).toHaveLength(1);

  // Ctrl: a second piece, not next to the first (on the other way).
  await map.click({ position: await at(8.0004, 47.0005), modifiers: ["Control"] });
  expect(await keys(map)).toHaveLength(2);
  // Ctrl on a picked piece takes it out again.
  await map.click({ position: await at(8.0004, 47.0005), modifiers: ["Control"] });
  expect(await keys(map)).toHaveLength(1);

  // Shift: from the first piece to a piece on the other street, routed over the crossing.
  await map.click({ position: await at(8.001, 47.0009), modifiers: ["Shift"] });
  const between = await keys(map);
  expect(between.length).toBeGreaterThan(3);

  // A plain click starts over; a double click takes the whole street.
  await map.click({ position: await at(8.0016, 47.0005) });
  expect(await keys(map)).toHaveLength(1);
  await map.dblclick({ position: await at(8.0016, 47.0005) });
  await expect.poll(async () => (await keys(map)).length).toBe(16);
});
