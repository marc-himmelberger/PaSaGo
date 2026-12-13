import { expect, test } from "@playwright/test";

test("the server serves a page with an empty map and a result from the domain code", async ({ page }) => {
  await page.goto("/");

  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await expect(page.locator("canvas.maplibregl-canvas")).toBeVisible();

  // 100 m street -> 10 pieces, computed by the Rust domain code as WASM.
  await expect(page.getByTestId("piece-division")).toHaveText("Strasse von 100 m: 10 Stücke");
});

test("the page does not use browser location APIs", async ({ page }) => {
  await page.addInitScript(() => {
    const fail = () => {
      throw new Error("geolocation used");
    };
    navigator.geolocation.getCurrentPosition = fail;
    navigator.geolocation.watchPosition = fail as never;
  });
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/");
  await expect(page.getByTestId("piece-division")).toContainText("Stücke");
  expect(errors).toEqual([]);
});
