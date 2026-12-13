import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD } from "../test-env";

// PRD FR-44: the GPS diagnostics page for Platform Admins. No real GPS: the browser's
// Geolocation API answers with a fictional position set by Playwright.
const FICTIONAL_POSITION = { latitude: 47.0, longitude: 8.0, accuracy: 12 };

test.use({ permissions: ["geolocation"], geolocation: FICTIONAL_POSITION });

async function login(page: import("@playwright/test").Page) {
  await page.goto("/#admin");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();
}

test("the diagnostics page is not offered before the admin logs in", async ({ page }) => {
  await page.goto("/#admin");
  await expect(page.getByTestId("open-diagnostics")).toHaveCount(0);
  await expect(page.getByTestId("diagnostics")).toHaveCount(0);
});

test("a participant link never shows the diagnostics page", async ({ page }) => {
  await page.goto("/#join/abcdef");
  await expect(page.getByTestId("diagnostics")).toHaveCount(0);
  await expect(page.getByTestId("open-diagnostics")).toHaveCount(0);
});

test("the admin sees position, accuracy, update times, wake lock and interruptions", async ({ page }) => {
  await login(page);
  await page.getByTestId("open-diagnostics").click();
  const diagnostics = page.getByTestId("diagnostics");
  await expect(diagnostics).toBeVisible();

  await expect(page.getByTestId("diag-position")).toContainText("47.00000");
  await expect(page.getByTestId("diag-position")).toContainText("8.00000");
  await expect(page.getByTestId("diag-accuracy")).toContainText("12");
  await expect(page.getByTestId("diag-fixes")).not.toHaveText("0");
  await expect(page.getByTestId("diag-last-update")).not.toHaveText("–");
  await expect(page.getByTestId("diag-wakelock")).toBeVisible();
  await expect(page.getByTestId("diag-interruptions")).toContainText("Keine");

  // The page goes to the background and returns: one interruption with a time.
  const hide = (state: "hidden" | "visible") =>
    page.evaluate((s) => {
      Object.defineProperty(document, "visibilityState", { configurable: true, get: () => s });
      document.dispatchEvent(new Event("visibilitychange"));
    }, state);
  await hide("hidden");
  await expect(page.getByTestId("diag-interruption")).toHaveCount(1);
  await expect(page.getByTestId("diag-interruption").first()).toContainText("Hintergrund");
  await hide("visible");
  await expect(page.getByTestId("diag-interruption").first()).toContainText("zurück");
});

test("a denied location is reported", async ({ browser }) => {
  const context = await browser.newContext({ baseURL: test.info().project.use.baseURL, permissions: [] });
  const page = await context.newPage();
  await login(page);
  await page.getByTestId("open-diagnostics").click();
  await expect(page.getByTestId("diag-error")).toBeVisible();
  await context.close();
});
