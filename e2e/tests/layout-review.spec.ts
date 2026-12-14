import { expect, test } from "@playwright/test";
import { login, confirmDialog } from "../admin-helpers";

// Runs against the server with the fake Overpass API (see overpass-stub.mjs): the first import of a
// municipality gives street data version 1 of Musterhausen, the second one the changed version 2
// (Kurzgasse renamed, Mittelweg removed, Hauptstrasse split into two ways).

// An export drawn on version 1, as another PaSaGo installation would have written it.
const EXPORT = {
  format: "pasago-area-layout",
  format_version: 1,
  name: "Alte Aufteilung",
  municipality: { osm_relation_id: 515151, name: "Mustersee" },
  street_data_version: 1,
  areas: [
    { id: 1, name: "Nord", polygon: [[7.9998, 46.999], [8.0006, 46.999], [8.0006, 47.002], [7.9998, 47.002]] },
  ],
  pieces: [
    {
      way: 1001,
      index: 0,
      street: "Hauptstrasse",
      geometry: [[8.0, 47.0], [8.0, 47.0000899]],
      area: 1,
    },
    {
      way: 1002,
      index: 0,
      street: "Kurzgasse",
      geometry: [[8.0003953, 47.0], [8.0003953, 47.0001619]],
      area: 1,
    },
    {
      way: 1003,
      index: 0,
      street: "Mittelweg",
      geometry: [[8.0007905, 47.0], [8.0007905, 47.0001259]],
      marking: "no_entrances",
    },
  ],
};

test("importing an older export on a newer street data version lists the changed pieces", async ({ page }) => {
  await login(page);

  await page.getByTestId("relation").fill("515151");
  await page.getByTestId("name").fill("Mustersee");
  await page.getByRole("button", { name: "Gemeinde anlegen" }).click();
  const municipality = page.getByTestId("municipality").filter({ hasText: "Mustersee" });
  await municipality.getByRole("button", { name: "Import starten" }).click();
  await expect(municipality.getByTestId("version")).toHaveCount(1);
  // The re-import adds version 2 and changes nothing else.
  await municipality.getByRole("button", { name: "Import starten" }).click();
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await expect(municipality.getByTestId("version")).toHaveCount(2);
  await municipality.getByTestId("open-municipality").click();

  await municipality.getByTestId("layout-import").setInputFiles({
    name: "alt.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify(EXPORT)),
  });
  await expect(municipality.getByTestId("layouts-message")).toHaveText("Gebietsaufteilung importiert");
  const layout = municipality.getByTestId("layout").filter({ hasText: "Alte Aufteilung" });
  await expect(layout).toContainText("Strassendaten-Version 2");

  const review = municipality.getByTestId("review");
  await expect(review).toContainText("Geänderte Stücke prüfen");
  const pieces = review.getByTestId("changed-piece");
  await expect(pieces).toHaveCount(2);
  await expect(pieces.filter({ hasText: "Kurzgasse" })).toContainText("Gebiet Nord");
  await expect(pieces.filter({ hasText: "Mittelweg" })).toContainText("keine Hauseingänge");
  await expect(review).not.toContainText("Hauptstrasse");

  await review.getByRole("button", { name: "Prüfung abschliessen" }).click();
  await expect(review).toHaveCount(0);
});
