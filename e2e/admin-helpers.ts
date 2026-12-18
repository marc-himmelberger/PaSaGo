import { expect, type Locator, type Page } from "@playwright/test";
import { ADMIN_PASSWORD } from "./test-env";

/** Logs in on the admin page and waits for the home page (the list of municipalities). */
export async function login(page: Page) {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();
  await expect(page.getByRole("heading", { name: "Gemeinden", exact: true })).toBeVisible();
}

/** Opens the page of a municipality from the home page and returns the locator of its root. */
export async function openMunicipality(page: Page, name: string) {
  await page.getByTestId("municipality").filter({ hasText: name }).getByTestId("open-municipality").click();
  const municipality = page.getByTestId("municipality").filter({ hasText: name });
  await expect(page.getByRole("heading", { name, level: 1 })).toBeVisible();
  return municipality;
}

// Geometry of the fictional demo streets (crates/server/tests/fixtures/musterhausen_v1.json): the pieces span
// lon 8.0 to 8.00198 and lat 47.0 to 47.0009. The editor fits the map to them with 60 px padding, so the
// scale follows from the map's size: the smaller of what the height and the width allow.
const LON_CENTER = 8.00099;
const LAT_CENTER = 47.00045;
const LAT_SPAN = 0.0009;
const LON_SPAN = 0.00198;
const LAT_PER_LON = 111_195 / 75_900; // metres per degree: latitude over longitude at 47 deg

/** The position inside the editor map (for `click({position})`) of a longitude and latitude. */
export async function pointOn(map: Locator, lon: number, lat: number) {
  const box = (await map.boundingBox())!;
  const perDegree = Math.min((box.height - 120) / (LAT_SPAN * LAT_PER_LON), (box.width - 120) / LON_SPAN);
  return {
    x: box.width / 2 + (lon - LON_CENTER) * perDegree,
    y: box.height / 2 - (lat - LAT_CENTER) * perDegree * LAT_PER_LON,
  };
}

/** Draws a rectangular area over the full height of the demo streets, between two longitudes. */
export async function drawArea(page: Page, map: Locator, name: string, lonWest: number, lonEast: number) {
  await page.getByRole("button", { name: "Gebiet zeichnen" }).click();
  for (const [lon, lat] of [
    [lonWest, 46.9999],
    [lonEast, 46.9999],
    [lonEast, 47.001],
    [lonWest, 47.001],
  ]) {
    await map.click({ position: await pointOn(map, lon, lat) });
  }
  await expect(page.getByTestId("draft-points")).toHaveText("4 Punkte");
  await page.getByTestId("area-name").fill(name);
  await page.getByRole("button", { name: "Gebiet speichern" }).click();
}

/** The confirmation dialog that is open right now (every page that can ask has its own, closed ones). */
export const confirmDialog = (page: Page) => page.locator('dialog[open][data-testid="confirm-dialog"]');

/** The geographic box the editor fits the map to (the extent of the pieces of a municipality). */
export type Box = { lonMin: number; lonMax: number; latMin: number; latMax: number };

/** Like {@link pointOn}, for any municipality: the map is fitted to the box with 60 px padding. */
export async function pointOnBox(map: Locator, box: Box, lon: number, lat: number) {
  const rect = (await map.boundingBox())!;
  const lonSpan = box.lonMax - box.lonMin;
  const latSpan = box.latMax - box.latMin;
  const perDegree = Math.min((rect.height - 120) / (latSpan * LAT_PER_LON), (rect.width - 120) / lonSpan);
  return {
    x: rect.width / 2 + (lon - (box.lonMin + box.lonMax) / 2) * perDegree,
    y: rect.height / 2 - (lat - (box.latMin + box.latMax) / 2) * perDegree * LAT_PER_LON,
  };
}
