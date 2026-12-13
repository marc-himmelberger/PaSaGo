import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD } from "../test-env";

test("without the password no setup function is reachable", async ({ page, request }) => {
  for (const [method, path] of [
    ["GET", "/api/admin/municipalities"],
    ["POST", "/api/admin/municipalities"],
    ["POST", "/api/admin/municipalities/1/import"],
  ] as const) {
    const res = await request.fetch(path, { method, headers: { Authorization: "Bearer wrong" } });
    expect(res.status(), `${method} ${path}`).toBe(401);
  }

  await page.goto("/#admin");
  await page.getByTestId("password").fill("wrong");
  await page.getByRole("button", { name: "Anmelden" }).click();
  await expect(page.getByTestId("message")).toHaveText("Falsches Passwort");
  await expect(page.getByTestId("municipalities")).toHaveCount(0);
});

test("the admin creates a municipality, imports it and sees the street data version", async ({ page }) => {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();

  await page.getByTestId("relation").fill("424242");
  await page.getByTestId("name").fill("Musterhausen");
  await page.getByRole("button", { name: "Gemeinde anlegen" }).click();
  const municipality = page.getByTestId("municipality").filter({ hasText: "Musterhausen" });
  await expect(municipality).toBeVisible();

  await municipality.getByRole("button", { name: "Import starten" }).click();
  await expect(page.getByTestId("message")).toHaveText("Import abgeschlossen");
  await expect(municipality.getByTestId("version").first()).toHaveText("Strassendaten-Version 1: 24 Stücke");
});
