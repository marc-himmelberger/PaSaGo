import { expect, test } from "@playwright/test";
import { DEMO_URL } from "../test-env";

// Show Mode (glossary): simulated vehicles carry out a demo collection by themselves. With
// manual=1 the simulated time only passes through window.pasagoShow.step.
test("simulated vehicles collect and control a whole collection", async ({ page }) => {
  await page.goto(`${DEMO_URL}/#demo/show?manual=1`);
  const show = page.getByTestId("show");
  await expect(show).toHaveAttribute("data-ready", "true");
  // Musterhausen has three areas: four vehicles.
  await expect(page.getByTestId("show-vehicle")).toHaveCount(4);
  await expect(page.getByTestId("show-progress")).toHaveAttribute("data-percent", "0");

  const step = (seconds: number) =>
    page.evaluate((s) => (window as unknown as { pasagoShow: { step(s: number): Promise<void> } }).pasagoShow.step(s), seconds);
  await step(600);
  await expect.poll(async () => Number(await page.getByTestId("show-progress").getAttribute("data-percent"))).toBeGreaterThan(0);

  for (let i = 0; i < 100 && (await show.getAttribute("data-finished")) !== "true"; i++) await step(600);
  await expect(show).toHaveAttribute("data-finished", "true");
  await expect(page.getByTestId("show-progress")).toHaveAttribute("data-percent", "100");
  await expect(page.getByTestId("show-vehicles").locator('li[data-activity="finished"]')).toHaveCount(4);

  const camera = page.getByTestId("show-camera");
  await expect(camera).toContainText("Übersicht");
  await camera.click();
  await expect(camera).toContainText("Team Ente");
  for (let i = 0; i < 4; i++) await camera.click();
  await expect(camera).toContainText("Automatisch");
  await camera.click();
  await expect(camera).toContainText("Übersicht");
});
