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
async function collection(request: APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Strasse ${day}` } })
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
