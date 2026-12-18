import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { sharePosition } from "../helpers";

// Issue #28 parts 1 to 3 (demo flavour only): steering along the streets with W/S and A/D,
// the free mode as a toggle, a precise position anchor with the label beside it, and the
// noisy GPS fixes as small blue dots while the marker follows the true position.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

type Script = {
  drive(steps: { keys?: string; ticks: number; jump?: [number, number] }[]): Promise<void>;
  setFree(free: boolean): Promise<void>;
  truePosition(): Promise<[number, number] | undefined>;
};
declare global {
  interface Window {
    pasagoScript: Script;
  }
}

/** One area around Hauptstrasse (way 1001, lon 8.0, 100 m north from lat 47.0). */
async function collection(request: APIRequestContext, day: string, municipality = 1) {
  const layout = await (
    await request.post(`/api/admin/municipalities/${municipality}/layouts`, { headers: AUTH, data: { name: `Strasse ${day}` } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Mitte", polygon: [[7.998, 46.998], [8.004, 46.998], [8.004, 47.004], [7.998, 47.004]] },
  });
  const created = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })
  ).json();
  return { joinPath: created.join_path as string, token: created.token as string };
}

async function joined(page: Page, joinPath: string, flags: string, team: string) {
  const [path, hash] = joinPath.split("#");
  await page.goto(`${path}${flags}#${hash}`);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await page.getByTestId("new-vehicle").click();
  await page.getByTestId("team-name").fill(team);
  await page.getByTestId("icon-owl").click();
  await page.getByRole("button", { name: "Anlegen" }).click();
  await expect(page.getByTestId("vehicle").filter({ hasText: team })).toHaveCount(1);
}

const collectedOf = (page: Page, token: string, way: number) =>
  page.evaluate(
    async ([t, w]) => {
      const session = localStorage.getItem(`pasago-session-${t}`) ?? "";
      const res = await fetch(`/api/collections/${t}/pieces`, { headers: { "X-Session": session } });
      const all: { properties: { way: number; index: number; status: string } }[] = (await res.json()).features;
      return all.filter((f) => f.properties.way === w && f.properties.status === "collected").length;
    },
    [token, way] as const,
  );

test("W follows the street from beside it and marks it; the free mode leaves the street", async ({ request, page }) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-09-01");
  // 30 m west of Hauptstrasse: out of snapping distance for free movement.
  await joined(page, c.joinPath, "?simulator=7&noise=0&manual=1&start=7.9996,47.0003", "Strassenfolger");
  await sharePosition(page);
  await page.getByTestId("run-start").click();
  await expect(page.getByTestId("run-stop")).toBeVisible();

  await page.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 16 }]));
  const [lon, lat] = (await page.evaluate(() => window.pasagoScript.truePosition()))!;
  expect(lon).toBeCloseTo(8.0, 6);
  // Hauptstrasse ends at 47.0009 (100 m): the vehicle stops at the dead end instead of leaving it.
  expect(lat).toBeGreaterThan(47.0008);
  expect(lat).toBeLessThanOrEqual(47.0009 + 1e-7);
  await expect.poll(() => collectedOf(page, c.token, 1001), { timeout: 15_000 }).toBeGreaterThanOrEqual(4);

  // A and D only choose at junctions: on a plain street they change nothing.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "d", ticks: 4 }]));
  expect((await page.evaluate(() => window.pasagoScript.truePosition()))![0]).toBeCloseTo(8.0, 6);

  // Free mode: D moves east, off the street.
  await page.evaluate(() => window.pasagoScript.setFree(true));
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "d", ticks: 6 }]));
  expect((await page.evaluate(() => window.pasagoScript.truePosition()))![0]).toBeGreaterThan(8.0003);
  // The key F toggles back; the vehicle returns to the nearest street point.
  await page.keyboard.press("f");
  await page.evaluate(() => window.pasagoScript.drive([{ ticks: 1 }]));
  expect((await page.evaluate(() => window.pasagoScript.truePosition()))![0]).toBeCloseTo(8.0, 6);
});

// Regression (issue #28): turning at a junction did not work on real data, because the pieces
// of a street are cut by length and a side street ends in the middle of a piece, not at a piece
// end. Querstrasse (way 1101, lat 47.0006, from lon 8.0014 east to 8.0026) has a side street,
// Stichweg (way 1102), ending at its middle vertex (lon 8.002, 45 m from the start); Stichweg
// runs 33 m north.
async function onQuerstrasse(page: Page, request: APIRequestContext, day: string, team: string) {
  // The fictional municipality Kreuzhausen (relation 626262, served by the Overpass stub).
  const list = async (): Promise<{ id: number; name: string }[]> =>
    (await request.get("/api/admin/municipalities", { headers: AUTH })).json();
  let m = (await list()).find((x) => x.name === "Kreuzhausen");
  if (!m) {
    // The other test may create it at the same moment: then it is in the list afterwards.
    await request.post("/api/admin/municipalities", { headers: AUTH, data: { osm_relation_id: 626262, name: "Kreuzhausen" } });
    m = (await list()).find((x) => x.name === "Kreuzhausen")!;
    await request.post(`/api/admin/municipalities/${m.id}/import`, { headers: AUTH });
  }
  const c = await collection(request, day, m.id);
  await joined(page, c.joinPath, "?simulator=5&noise=0&manual=1&start=8.0014,47.0006", team);
  await sharePosition(page);
  await page.getByTestId("run-start").click();
  await expect(page.getByTestId("run-stop")).toBeVisible();
  return c;
}
const position = (page: Page) => page.evaluate(() => window.pasagoScript.truePosition());

test("A at a junction in the middle of a piece turns into the side street, and marks the street before it", async ({
  request,
  page,
}) => {
  test.setTimeout(120_000);
  const c = await onQuerstrasse(page, request, "2027-09-03", "Abbieger");
  // Heading east, A is left: north into Stichweg (the junction is 45 m on, then 55 m more).
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "wa", ticks: 20 }]));
  const [lon, lat] = (await position(page))!;
  expect(lon).toBeCloseTo(8.002, 6);
  expect(lat).toBeGreaterThan(47.0006 + 0.0002);
  // Stichweg ends at lat 47.0009: the vehicle stops at the dead end.
  expect(lat).toBeLessThanOrEqual(47.0009 + 1e-7);
  // Querstrasse up to the junction counts as driven.
  await expect.poll(() => collectedOf(page, c.token, 1101), { timeout: 15_000 }).toBeGreaterThanOrEqual(4);
  // The turn does not stop the marking: Stichweg is driven and marked too (it joins in the middle of a piece).
  await expect.poll(() => collectedOf(page, c.token, 1102), { timeout: 15_000 }).toBeGreaterThanOrEqual(3);

  // S backs down Stichweg; D then turns right as seen from the travel direction (south): west.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "sd", ticks: 30 }]));
  const back = (await position(page))!;
  expect(back[1]).toBeCloseTo(47.0006, 6);
  expect(back[0]).toBeLessThan(8.002 - 0.0001);
});

test("W continues straight at a junction without steering, a turn key pressed a moment early still counts", async ({
  request,
  page,
}) => {
  test.setTimeout(120_000);
  await onQuerstrasse(page, request, "2027-09-04", "Geradeaus");
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 20 }]));
  const [lon, lat] = (await position(page))!;
  expect(lat).toBeCloseTo(47.0006, 6);
  // Querstrasse ends at lon 8.0026 (dead end).
  expect(lon).toBeCloseTo(8.0026, 5);

  // Back to the start, then A released 10 m before the junction: the junction still turns.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "s", ticks: 40 }]));
  expect((await position(page))![0]).toBeCloseTo(8.0014, 5);
  await page.evaluate(() =>
    window.pasagoScript.drive([
      { keys: "w", ticks: 7 },
      { keys: "a", ticks: 1 },
      { keys: "w", ticks: 8 },
    ]),
  );
  const [lon2, lat2] = (await position(page))!;
  expect(lon2).toBeCloseTo(8.002, 6);
  expect(lat2).toBeGreaterThan(47.0006 + 0.0001);
});

test("the marker shows the exact position with the label beside it, and noisy fixes are blue dots", async ({
  request,
  page,
}) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-09-02");
  await joined(page, c.joinPath, "?simulator=3&noise=8&manual=1", "Punktgenau");
  await sharePosition(page);
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 5 }]));
  await expect(page.getByTestId("map")).toHaveAttribute("data-gps-dots", "5");
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 40 }]));
  // Only the last fixes stay.
  await expect(page.getByTestId("map")).toHaveAttribute("data-gps-dots", "25");

  const marker = page.locator(".vehicle-marker");
  await expect(marker).toHaveCount(1);
  await expect(marker).toContainText("Punktgenau");
  const anchor = (await marker.locator(".anchor").boundingBox())!;
  const label = (await marker.locator(".label").boundingBox())!;
  // A small dot, with the label to its right and not covering it.
  expect(anchor.width).toBeLessThanOrEqual(16);
  expect(anchor.x + anchor.width).toBeLessThanOrEqual(label.x + 1);
  expect(Math.abs(anchor.y + anchor.height / 2 - (label.y + label.height / 2))).toBeLessThan(4);
});
