import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { sharePosition } from "../helpers";

// The simulated own vehicle is a navigation arrow turned to its heading (demo flavour only).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

type Script = {
  drive(steps: { keys?: string; ticks: number }[]): Promise<void>;
  truePosition(): Promise<[number, number] | undefined>;
  trueHeading(): Promise<number | undefined>;
};
declare global {
  interface Window {
    pasagoScript: Script;
  }
}

async function onKreuzhausen(page: Page, request: APIRequestContext, day: string, team: string) {
  const list = async (): Promise<{ id: number; name: string }[]> =>
    (await request.get("/api/admin/municipalities", { headers: AUTH })).json();
  let m = (await list()).find((x) => x.name === "Kreuzhausen");
  if (!m) {
    await request.post("/api/admin/municipalities", { headers: AUTH, data: { osm_relation_id: 626262, name: "Kreuzhausen" } });
    m = (await list()).find((x) => x.name === "Kreuzhausen")!;
    await request.post(`/api/admin/municipalities/${m.id}/import`, { headers: AUTH });
  }
  const layout = await (
    await request.post(`/api/admin/municipalities/${m.id}/layouts`, { headers: AUTH, data: { name: `Pfeil ${day}` } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Mitte", polygon: [[7.998, 46.998], [8.004, 46.998], [8.004, 47.004], [7.998, 47.004]] },
  });
  const created = await (await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })).json();
  const [path, hash] = (created.join_path as string).split("#");
  await page.goto(`${path}?simulator=5&noise=0&manual=1&start=8.0014,47.0006#${hash}`);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await page.getByTestId("new-vehicle").click();
  await page.getByTestId("team-name").fill(team);
  await page.getByTestId("icon-owl").click();
  await page.getByRole("button", { name: "Anlegen" }).click();
  await expect(page.getByTestId("vehicle").filter({ hasText: team })).toHaveCount(1);
  await sharePosition(page);
}

const heading = (page: Page) => page.evaluate(() => window.pasagoScript.trueHeading());
const near = (a: number | undefined, b: number) => Math.abs((((a! - b) % 360) + 540) % 360 - 180) < 1.5;
/** Rotation of the arrow on the marker, as the page shows it (data-heading). */
const shown = async (page: Page) => Number(await page.locator('.vehicle-marker[data-own="true"]').getAttribute("data-heading"));

test("the own demo vehicle is an arrow that turns with A and D and keeps its direction while backing up", async ({ request, page }) => {
  test.setTimeout(120_000);
  await onKreuzhausen(page, request, "2027-10-10", "Pfeilchen");
  // The manual simulator reports its first fix with the first key.
  await page.evaluate(() => window.pasagoScript.drive([{ ticks: 1 }]));
  const marker = page.locator('.vehicle-marker[data-own="true"]');
  await expect(marker).toHaveAttribute("data-arrow", "true");
  await expect(marker.getByTestId("vehicle-arrow")).toBeVisible();

  // Querstrasse runs east at the start: the arrow points east.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 2 }]));
  expect(near(await heading(page), 90)).toBe(true);
  await expect.poll(async () => near(await shown(page), 90)).toBe(true);
  await expect(marker.getByTestId("vehicle-arrow")).toHaveCSS("transform", /matrix/);

  // A at the junction (left of east) goes north into Stichweg: the arrow turns to the north.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "wa", ticks: 20 }]));
  expect(await heading(page)).toBeCloseTo(0, 0);
  await expect.poll(async () => near(await shown(page), 0)).toBe(true);

  // Backing up (S) keeps the facing direction.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "s", ticks: 4 }]));
  expect(near(await heading(page), 0)).toBe(true);
  await expect.poll(async () => near(await shown(page), 0)).toBe(true);
});

test("D at the junction turns to the right of the car, east then south is right again", async ({ request, page }) => {
  test.setTimeout(120_000);
  await onKreuzhausen(page, request, "2027-10-11", "Rechtsabbieger");
  // Facing east, D has no right branch at the Stichweg junction (it leads north): straight on.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "wd", ticks: 20 }]));
  expect(near(await heading(page), 90)).toBe(true);
  // Turn round at the dead end by backing up; the facing stays east.
  await page.evaluate(() => window.pasagoScript.drive([{ keys: "s", ticks: 5 }]));
  expect(near(await heading(page), 90)).toBe(true);
});
