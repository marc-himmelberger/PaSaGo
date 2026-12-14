import { DEMO_URL } from "../test-env";
import { expect, test } from "@playwright/test";
import { drawArea, login, openMunicipality, pointOn, confirmDialog } from "../admin-helpers";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

test("the admin draws areas on the demo municipality and sees their pieces assigned", async ({ page }) => {
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  await municipality.getByTestId("layout-new-name").fill("Gemeinde (Verein A)");
  await municipality.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();

  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");

  const draw = (name: string, lonWest: number, lonEast: number) => drawArea(page, map, name, lonWest, lonEast);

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
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");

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
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await expect(municipality.getByTestId("layout").filter({ hasText: "Verein Beta" })).toHaveCount(0);
  await expect(layoutC).toHaveCount(1);
});
