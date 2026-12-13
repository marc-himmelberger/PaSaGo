import { DEMO_URL } from "../test-env";
import { expect, test, type Locator } from "@playwright/test";
import { ADMIN_PASSWORD } from "../test-env";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

// Same map geometry as layouts.spec.ts: the editor fits the demo streets into the map.
const LON_CENTER = 8.00099;
const LAT_CENTER = 47.00045;
const LAT_SPAN = 0.0009;
const LAT_PER_LON = 111_195 / 75_900;

async function pointOn(map: Locator, lon: number, lat: number) {
  const box = (await map.boundingBox())!;
  const perDegree = (box.height - 120) / (LAT_SPAN * LAT_PER_LON);
  return {
    x: box.width / 2 + (lon - LON_CENTER) * perDegree,
    y: box.height / 2 - (lat - LAT_CENTER) * perDegree * LAT_PER_LON,
  };
}

test("the admin splits a border street into halves and marks streets as excluded", async ({ page }) => {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();
  const municipality = page.getByTestId("municipality").filter({ hasText: "Musterhausen" });
  await municipality.getByTestId("layout-new-name").fill("Markierungen (Verein M)");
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
    await page.getByTestId("area-name").fill(name);
    await page.getByRole("button", { name: "Gebiet speichern" }).click();
  }
  await draw("Nord", 7.9998, 8.0006);
  await draw("Süd", 8.0006, 8.0022);
  const lengths = page.getByTestId("area-length");
  await expect(map).toHaveAttribute("data-assigned", "24");
  const metres = async (i: number) => parseInt((await lengths.nth(i).textContent())!, 10);
  const northBefore = await metres(0);
  const southBefore = await metres(1);

  // Halves: Kurzgasse lies in Nord; give its right half to Süd. Half of it moves over.
  await map.click({ position: await pointOn(map, 8.0004, 47.00008) });
  await expect(page.getByTestId("selected-piece")).toContainText("Kurzgasse");
  await page.getByTestId("left-area").selectOption({ label: "Nord" });
  await page.getByTestId("right-area").selectOption({ label: "Süd" });
  await page.getByRole("button", { name: "Strassenseiten zuweisen" }).click();
  await expect(lengths.nth(1)).not.toHaveText(`${southBefore} m`);
  await expect.poll(() => metres(0)).toBeLessThan(northBefore);
  expect(await metres(1)).toBeGreaterThan(southBefore);
  await expect(map).toHaveAttribute("data-assigned", "24");

  // Markings: the whole Hauptstrasse (10 pieces) is excluded and not counted any more.
  const northWithHalves = await metres(0);
  await map.click({ position: await pointOn(map, 8.0, 47.00045) });
  await expect(page.getByTestId("selected-piece")).toContainText("Hauptstrasse");
  await page.getByTestId("marking-choice").selectOption({ label: "nicht befahrbar" });
  await page.getByRole("button", { name: "Ganze Strasse markieren" }).click();
  await expect(map).toHaveAttribute("data-excluded", "10");
  await expect(page.getByTestId("piece-excluded")).toBeVisible();
  await expect.poll(() => metres(0)).toBeLessThan(northWithHalves);
  expect(await metres(1)).toBeGreaterThan(southBefore);

  // Removing the marking brings the street back into the count.
  await page.getByTestId("marking-choice").selectOption({ label: "keine" });
  await page.getByRole("button", { name: "Ganze Strasse markieren" }).click();
  await expect(map).toHaveAttribute("data-excluded", "0");
  await expect.poll(() => metres(0)).toBe(northWithHalves);
});
