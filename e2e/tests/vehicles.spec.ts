import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD } from "../test-env";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: "http://127.0.0.1:4175" });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

test("two windows see vehicles and who is where, live", async ({ request, browser }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Fahrzeuge" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-12" } })
  ).json();

  async function window(nickname: string) {
    const context = await browser.newContext({ baseURL: "http://127.0.0.1:4175" });
    const page = await context.newPage();
    await page.goto(collection.join_path);
    await page.getByTestId("nickname").fill(nickname);
    await page.getByRole("button", { name: "Beitreten" }).click();
    await expect(page.getByTestId("vehicles")).toBeVisible();
    return page;
  }
  const anna = await window("Anna");
  const ben = await window("Ben");

  // Both start at the collection point.
  await expect(anna.getByTestId("participant")).toHaveText(["Anna", "Ben"]);

  // Anna creates a vehicle with a team name and an icon.
  await anna.getByTestId("new-vehicle").click();
  await anna.getByTestId("team-name").fill("Rote Raben");
  await anna.getByTestId("icon-owl").click();
  await anna.getByRole("button", { name: "Anlegen" }).click();
  await expect(anna.getByTestId("vehicle")).toHaveCount(1);
  await expect(anna.getByTestId("participant")).toHaveText(["Ben"]);

  // Ben sees it live, with Anna in it, and the taken icon is disabled for him.
  await expect(ben.getByTestId("vehicle")).toContainText("Rote Raben");
  await expect(ben.getByTestId("vehicle-members")).toHaveText("Anna");
  await expect(ben.getByTestId("participant")).toHaveText(["Ben"]);
  await ben.getByTestId("new-vehicle").click();
  await expect(ben.getByTestId("icon-owl")).toBeDisabled();
  await expect(ben.getByTestId("icon-duck")).toBeEnabled();
  await ben.getByRole("button", { name: "Abbrechen" }).click();

  // Ben joins; Anna sees both in the vehicle and nobody at the collection point.
  await ben.getByTestId("join-vehicle").click();
  await expect(anna.getByTestId("vehicle-members").locator("li")).toHaveText(["Anna", "Ben"]);
  await expect(anna.getByTestId("participant")).toHaveCount(0);

  // A reload rebuilds the same state from the log.
  await anna.reload();
  await expect(anna.getByTestId("vehicle")).toContainText("Rote Raben");
  await expect(anna.getByTestId("vehicle-members").locator("li")).toHaveText(["Anna", "Ben"]);
});
