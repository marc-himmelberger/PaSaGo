import { DEMO_URL } from "../test-env";
import { expect, test, type Locator } from "@playwright/test";
import { ADMIN_PASSWORD } from "../test-env";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

// Geometry of the fictional demo streets (crates/server/tests/fixtures/musterhausen_v1.json):
// the pieces span lon 8.0 to 8.00198 and lat 47.0 to 47.0009. The editor fits the map to them
// with 60 px padding; for these bounds the map's height decides the scale, so a position on the
// map can be computed from the map's size.
const LON_CENTER = 8.00099;
const LAT_CENTER = 47.00045;
const LAT_SPAN = 0.0009;
const LAT_PER_LON = 111_195 / 75_900; // metres per degree: latitude over longitude at 47 deg

async function pointOn(map: Locator, lon: number, lat: number) {
  const box = (await map.boundingBox())!;
  const perDegree = (box.height - 120) / (LAT_SPAN * LAT_PER_LON);
  return {
    x: box.width / 2 + (lon - LON_CENTER) * perDegree,
    y: box.height / 2 - (lat - LAT_CENTER) * perDegree * LAT_PER_LON,
  };
}

test("the admin draws areas on the demo municipality and sees their pieces assigned", async ({ page }) => {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();

  const municipality = page.getByTestId("municipality").filter({ hasText: "Musterhausen" });
  await municipality.getByTestId("layout-new-name").fill("Gemeinde (Verein A)");
  await municipality.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();

  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");

  async function draw(name: string, lonWest: number, lonEast: number) {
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

  // Hauptstrasse (10 pieces) and Kurzgasse (1) in the west, the remaining 13 pieces in the east.
  await draw("Nord", 7.9998, 8.0006);
  const areas = page.getByTestId("area");
  await expect(areas).toHaveCount(1);
  await expect(areas.nth(0).getByTestId("area-pieces")).toHaveText("11 Stücke");

  await draw("Süd", 8.0006, 8.0022);
  await expect(areas).toHaveCount(2);
  await expect(areas.nth(1).getByTestId("area-pieces")).toHaveText("13 Stücke");
  await expect(map).toHaveAttribute("data-assigned", "24");

  // Reassign the border piece Kurzgasse to the other area.
  await map.click({ position: await pointOn(map, 8.0004, 47.00008) });
  await expect(page.getByTestId("selected-piece")).toContainText("Kurzgasse");
  await page.getByTestId("target-area").selectOption({ label: "Süd" });
  await page.getByRole("button", { name: "Stück zuweisen" }).click();
  await expect(areas.nth(0).getByTestId("area-pieces")).toHaveText("10 Stücke");
  await expect(areas.nth(1).getByTestId("area-pieces")).toHaveText("14 Stücke");
});

test("layouts are created, renamed and deleted independently", async ({ page }) => {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();
  const municipality = page.getByTestId("municipality").filter({ hasText: "Musterhausen" });

  for (const name of ["Verein B", "Verein C"]) {
    await municipality.getByTestId("layout-new-name").fill(name);
    await municipality.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();
    await page.getByRole("button", { name: "Schliessen" }).click();
  }
  const layoutB = municipality.getByTestId("layout").filter({ hasText: "Verein B" });
  const layoutC = municipality.getByTestId("layout").filter({ hasText: "Verein C" });
  await expect(layoutC).toHaveCount(1);

  await layoutB.getByRole("button", { name: "Umbenennen" }).click();
  await page.getByTestId("rename-input").fill("Verein Beta");
  await page.getByRole("button", { name: "Speichern", exact: true }).click();
  await expect(municipality.getByTestId("layout").filter({ hasText: "Verein Beta" })).toHaveCount(1);
  await expect(layoutC).toHaveCount(1);

  await municipality.getByTestId("layout").filter({ hasText: "Verein Beta" }).getByRole("button", { name: "Löschen" }).click();
  await municipality.getByRole("button", { name: "Wirklich löschen" }).click();
  await expect(municipality.getByTestId("layout").filter({ hasText: "Verein Beta" })).toHaveCount(0);
  await expect(layoutC).toHaveCount(1);
});
