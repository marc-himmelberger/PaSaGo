import { DEMO_URL } from "../test-env";
import { expect, test, type Browser } from "@playwright/test";
import { login, openMunicipality, confirmDialog } from "../admin-helpers";
import { ADMIN_PASSWORD } from "../test-env";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

async function participant(browser: Browser, joinPath: string, nickname: string) {
  const context = await browser.newContext({ baseURL: DEMO_URL });
  const page = await context.newPage();
  await page.goto(joinPath);
  await page.getByTestId("nickname").fill(nickname);
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  return page;
}

test("participants join two parallel collections by link and only see their own", async ({
  page,
  request,
  browser,
}) => {
  // Setup by the Platform Admin: a layout with two areas.
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Sammlungen" } })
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

  // The admin creates a collection in the page and gets its join link on the overview.
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  await municipality.getByTestId("new-collection").click();
  await page.getByTestId("collection-layout").selectOption({ label: "Verein fuer Sammlungen" });
  await page.getByTestId("collection-day").fill("2099-05-08");
  await page.getByRole("button", { name: "Sammlung anlegen" }).click();
  const overview = page.getByTestId("collection-overview");
  await expect(overview).toBeVisible();
  const joinLink = overview.getByTestId("join-link");
  const firstPath = new URL((await joinLink.textContent())!).hash;

  // A second collection on the same day.
  const second = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2099-05-08" } })
  ).json();

  // The join page tells about location sharing before a nickname is chosen.
  const anna = await browser.newContext({ baseURL: DEMO_URL });
  const annaPage = await anna.newPage();
  await annaPage.goto(`/${firstPath}`);
  await expect(annaPage.getByTestId("location-notice")).toContainText("Positionen der Fahrzeuge");
  await annaPage.getByTestId("nickname").fill("Anna");
  await annaPage.getByRole("button", { name: "Beitreten" }).click();
  await expect(annaPage.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await expect(annaPage.getByTestId("map")).toHaveAttribute("data-pieces", "24");

  const ben = await participant(browser, `/${firstPath}`, "Ben");
  const carl = await participant(browser, second.join_path, "Carl");

  // Two participants in the first collection see each other, at the collection point.
  await expect(ben.getByTestId("participant")).toHaveText(["Anna", "Ben"]);
  await expect(annaPage.getByTestId("participant")).toHaveText(["Anna", "Ben"], { timeout: 10_000 });
  // The participant of the other collection sees only themselves.
  await expect(carl.getByTestId("participant")).toHaveText(["Carl"]);

  // The nickname survives a reload in the same browser session.
  await carl.reload();
  await expect(carl.getByTestId("me")).toContainText("Carl");

  // The admin closes the first collection early (FR-9), after a confirmation: participants keep
  // viewing, nobody can join.
  await expect(overview.getByTestId("collection-state")).toHaveText("Offen");
  await overview.getByTestId("close-now").click();
  await page.getByRole("button", { name: "Abbrechen" }).click();
  await expect(overview.getByTestId("collection-state")).toHaveText("Offen");
  await overview.getByTestId("close-now").click();
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await expect(overview.getByTestId("collection-state")).toHaveText("Geschlossen");
  await expect(annaPage.getByTestId("closed-banner")).toBeVisible({ timeout: 10_000 });
  await expect(annaPage.getByTestId("participant")).toHaveText(["Anna", "Ben"]);
  const late = await browser.newContext({ baseURL: DEMO_URL });
  const latePage = await late.newPage();
  await latePage.goto(`/${firstPath}`);
  await expect(latePage.getByTestId("closed-notice")).toBeVisible();
  await latePage.getByTestId("nickname").fill("Dora");
  await latePage.getByRole("button", { name: "Beitreten" }).click();
  await expect(latePage.getByTestId("join-error")).toContainText("geschlossen");
  // The other collection is not affected.
  await expect(carl.getByTestId("closed-banner")).toHaveCount(0);

  // Unknown links are reported.
  await ben.goto("/#join/00000000000000000000000000000000");
  await ben.reload();
  await expect(ben.getByTestId("unknown")).toBeVisible();
});

test("the map of the collection area survives losing the connection after joining (FR-37)", async ({
  request,
  browser,
}) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Vorladen" } })
  ).json();
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-05-09" } })
  ).json();

  const context = await browser.newContext({ baseURL: DEMO_URL });
  const page = await context.newPage();
  await page.goto(collection.join_path);
  await page.getByTestId("nickname").fill("Dora");
  await page.getByRole("button", { name: "Beitreten" }).click();
  const map = page.getByTestId("map");
  await expect(map).toHaveAttribute("data-ready", "true");
  await expect(map).toHaveAttribute("data-basemap", "preloaded");

  // The connection is lost; the map still loads tiles it has not shown before.
  await context.setOffline(true);
  await map.dblclick({ position: { x: 300, y: 300 } });
  await map.dblclick({ position: { x: 300, y: 300 } });
  await expect(map).toHaveAttribute("data-idle", /.+/);
  await expect(map).toHaveAttribute("data-map-errors", "0");
  await expect(map).toHaveAttribute("data-roads", /^[1-9]/);
});
