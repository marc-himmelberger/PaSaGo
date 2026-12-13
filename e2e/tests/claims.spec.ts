import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";

test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

test("vehicles claim areas, share them and switch claims, live (FR-14, FR-15)", async ({ request, browser }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Gebiete" } })
  ).json();
  for (const [name, w, e] of [
    ["Nord", 7.9998, 8.0006],
    ["Süd", 8.0006, 8.004],
  ] as const) {
    await request.post(`/api/admin/layouts/${layout.id}/areas`, {
      headers: AUTH,
      data: { name, polygon: [[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]] },
    });
  }
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-13" } })
  ).json();

  async function window(nickname: string) {
    const context = await browser.newContext({ baseURL: DEMO_URL });
    const page = await context.newPage();
    await page.goto(collection.join_path);
    await page.getByTestId("nickname").fill(nickname);
    await page.getByRole("button", { name: "Beitreten" }).click();
    await expect(page.getByTestId("claims")).toBeVisible();
    return page;
  }
  async function newVehicle(page: Awaited<ReturnType<typeof window>>, team: string, icon: string) {
    await page.getByTestId("new-vehicle").click();
    await page.getByTestId("team-name").fill(team);
    await page.getByTestId(`icon-${icon}`).click();
    await page.getByRole("button", { name: "Anlegen" }).click();
    await expect(page.getByTestId("vehicle").filter({ hasText: team })).toBeVisible();
  }
  const area = (page: Awaited<ReturnType<typeof window>>, name: string) =>
    page.getByTestId("claim-area").filter({ hasText: name });

  const anna = await window("Anna");
  const ben = await window("Ben");

  // Without a vehicle nobody can claim; vehicles need no position (no GPS here).
  await expect(anna.getByTestId("claim-button")).toHaveCount(0);
  await newVehicle(anna, "Rote Raben", "owl");
  await newVehicle(ben, "Blaue Igel", "hedgehog");

  // Anna claims Nord; Ben sees it.
  await area(anna, "Nord").getByTestId("claim-button").click();
  await expect(area(ben, "Nord").getByTestId("claimants")).toContainText("Rote Raben");

  // Ben claims the same area; both are shown.
  await area(ben, "Nord").getByTestId("claim-button").click();
  await expect(area(anna, "Nord").getByTestId("claimants")).toContainText("Rote Raben");
  await expect(area(anna, "Nord").getByTestId("claimants")).toContainText("Blaue Igel");

  // Anna claims Süd: the Nord claim is released.
  await area(anna, "Süd").getByTestId("claim-button").click();
  await expect(area(ben, "Süd").getByTestId("claimants")).toContainText("Rote Raben");
  await expect(area(ben, "Nord").getByTestId("claimants")).not.toContainText("Rote Raben");
  await expect(area(ben, "Nord").getByTestId("claimants")).toContainText("Blaue Igel");

  // A reload rebuilds the claims from the log.
  await ben.reload();
  await expect(area(ben, "Süd").getByTestId("claimants")).toContainText("Rote Raben");
});
