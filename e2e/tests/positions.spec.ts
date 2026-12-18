import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { openTab, sharePosition, stopSharing } from "../helpers";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

// No real GPS: the browser's real Geolocation API answers with a fictional position set by Playwright.
const FICTIONAL_POSITION = { latitude: 47.0, longitude: 8.0, accuracy: 10 };

test("a sharing vehicle appears live for others, outdated when it stops, and others stay in the list", async ({
  request,
  browser,
}) => {
  // Exception to the 45 s default: a position is outdated only after 30 s of real time (OUTDATED_AFTER_SECS in the domain crate).
  test.setTimeout(90_000);
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Standorte" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-12" } })
  ).json();

  async function window(nickname: string, withLocation: boolean) {
    const context = await browser.newContext({
      baseURL: DEMO_URL,
      ...(withLocation ? { permissions: ["geolocation"], geolocation: FICTIONAL_POSITION } : {}),
    });
    const page = await context.newPage();
    await page.goto(collection.join_path);
    // The notice about shared positions is shown before joining (FR-32).
    await expect(page.getByTestId("location-notice")).toContainText("Positionen der Fahrzeuge werden");
    await page.getByTestId("nickname").fill(nickname);
    await page.getByRole("button", { name: "Beitreten" }).click();
    await expect(page.getByTestId("positions")).toBeVisible();
    return page;
  }
  const anna = await window("Anna", true);
  const ben = await window("Ben", false);

  async function createVehicle(page: typeof anna, team: string, icon: string) {
    await page.getByTestId("new-vehicle").click();
    await page.getByTestId("team-name").fill(team);
    await page.getByTestId(`icon-${icon}`).click();
    await page.getByRole("button", { name: "Anlegen" }).click();
    await expect(page.getByTestId("vehicle").filter({ hasText: team })).toBeVisible();
    await openTab(page, "vehicle");
  }
  await createVehicle(anna, "Rote Raben", "owl");
  await createVehicle(ben, "Igel ohne GPS", "hedgehog");

  // Before sharing nobody is on the map.
  await expect(ben.getByTestId("position-entry").filter({ hasText: "Rote Raben" })).toContainText("keine Position");
  await expect(ben.locator(".vehicle-marker")).toHaveCount(0);

  await sharePosition(anna);

  // Ben sees Anna's vehicle on the map with team name and icon; his own stays in the list only.
  const marker = ben.locator(".vehicle-marker");
  await expect(marker).toHaveCount(1);
  await expect(marker).toContainText("Rote Raben");
  await expect(marker).toHaveAttribute("data-icon", "owl");
  await expect(marker).toHaveAttribute("data-outdated", "false");
  await expect(ben.getByTestId("position-entry").filter({ hasText: "Igel ohne GPS" })).toContainText("keine Position");

  // When the device stops sharing, the position stays but is recognisable as outdated.
  await stopSharing(anna);
  await expect(marker).toHaveAttribute("data-outdated", "true", { timeout: 60_000 });
  await expect(ben.getByTestId("position-entry").filter({ hasText: "Rote Raben" })).toContainText("veraltet");
});

test("sharing without a vehicle explains what to do", async ({ request, browser }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein ohne Fahrzeug" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-13" } })
  ).json();
  const context = await browser.newContext({
    baseURL: DEMO_URL,
    permissions: ["geolocation"],
    geolocation: FICTIONAL_POSITION,
  });
  const page = await context.newPage();
  await page.goto(collection.join_path);
  await page.getByTestId("nickname").fill("Carla");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await sharePosition(page);
  await expect(page.getByTestId("position-message")).toContainText("Fahrzeug");
});
