import { DEMO_URL } from "../test-env";
import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD } from "../test-env";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

test("the admin exports a layout and imports it as a new layout", async ({ page }) => {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();
  const municipality = page.getByTestId("municipality").filter({ hasText: "Musterhausen" });

  await municipality.getByTestId("layout-new-name").fill("Export Verein");
  await municipality.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();
  await page.getByRole("button", { name: "Schliessen" }).click();
  const layouts = municipality.getByTestId("layout").filter({ hasText: "Export Verein" });
  await expect(layouts).toHaveCount(1);

  const download = page.waitForEvent("download");
  await layouts.getByRole("button", { name: "Exportieren" }).click();
  const path = await (await download).path();
  const doc = JSON.parse(await readFile(path, "utf8"));
  expect(doc.format).toBe("pasago-area-layout");
  expect(doc.name).toBe("Export Verein");

  await municipality.getByTestId("layout-import").setInputFiles(path);
  await expect(layouts).toHaveCount(2);
  await expect(page.getByTestId("layouts-message")).toHaveText("Gebietsaufteilung importiert");

  // A file that is not an export is refused and adds nothing.
  await municipality.getByTestId("layout-import").setInputFiles({
    name: "kaputt.json",
    mimeType: "application/json",
    buffer: Buffer.from('{"hello": "world"}'),
  });
  await expect(page.getByTestId("layouts-message")).toContainText("Import fehlgeschlagen");
  await expect(layouts).toHaveCount(2);
});
