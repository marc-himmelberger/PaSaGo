import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_MULTI_URL } from "../test-env";

// The demo start page with several municipalities (a demo server with Musterhausen and Zweitdorf, see
// playwright.config.ts): a map, a panel with the area layouts and the embedded layout editor.
test.use({ baseURL: DEMO_MULTI_URL });

test.beforeAll(async ({ request }) => {
  // The demo's own admin path needs no password; the fictional second municipality comes from the Overpass stub.
  const created = await request.post("/api/demo/admin/municipalities", { data: { osm_relation_id: 515151, name: "Zweitdorf" } });
  expect([201, 400, 500]).toContain(created.status());
  const list = await (await request.get("/api/demo/admin/municipalities")).json();
  const second = list.find((m: { name: string }) => m.name === "Zweitdorf");
  if (second.versions.length === 0) expect((await request.post(`/api/demo/admin/municipalities/${second.id}/import`)).ok()).toBe(true);
});

test("the demo start page shows a map with the municipalities and starts the demo in the chosen one", async ({ page }) => {
  await page.goto("/#demo?seed=7&noise=0");
  await expect(page.getByTestId("village-chooser")).toBeVisible();
  await expect(page.getByTestId("village-map")).toHaveAttribute("data-ready", "true");
  await expect(page.getByTestId("village-hint")).toBeVisible();
  await expect(page.getByTestId("village-choice")).toHaveText(["Musterhausen", "Zweitdorf"]);

  await page.getByTestId("village-choice").nth(1).click();
  await expect(page.getByTestId("village-name")).toHaveText("Zweitdorf");
  await expect(page.getByTestId("demo-layout")).toContainText("Demo-Gebietsaufteilung");

  await page.getByTestId("start-demo").click();
  await page.waitForURL(/#join\//);
  await expect(page.getByTestId("nickname")).toHaveValue("Demo");
  const token = page.url().split("#join/")[1];
  const view = await page.evaluate(async (t) => {
    const joined = await (await fetch(`/api/join/${t}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: '{"nickname":"X"}' })).json();
    return (await fetch(`/api/collections/${t}`, { headers: { "X-Session": joined.session } })).json();
  }, token);
  expect(view.municipality).toBe("Zweitdorf");
});

test("the municipality's own area layouts are created, edited and used from the start page", async ({ page }) => {
  await page.goto("/#demo?seed=7&noise=0");
  await page.getByTestId("village-choice").first().click();
  await expect(page.getByTestId("village-name")).toHaveText("Musterhausen");

  // Create a layout and draw an area in the embedded editor (no link to #admin, no password).
  await page.getByTestId("layout-new-name").fill("Eigene Aufteilung");
  await page.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();
  await expect(page.getByTestId("embedded-editor")).toBeVisible();
  await expect(page.getByTestId("editor-map")).toHaveAttribute("data-ready", "true");
  expect(page.url()).toContain("#demo");
  await page.getByTestId("close-editor").click();

  await expect(page.getByTestId("layout-name")).toHaveText(["Eigene Aufteilung"]);
  await page.getByTestId("layout-choice").check();
  await page.getByTestId("start-demo").click();
  await page.waitForURL(/#join\//);
  const token = page.url().split("#join/")[1];
  const layout = await page.evaluate(async (t) => {
    const joined = await (await fetch(`/api/join/${t}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: '{"nickname":"X"}' })).json();
    return (await fetch(`/api/collections/${t}`, { headers: { "X-Session": joined.session } })).json();
  }, token);
  expect(layout.municipality).toBe("Musterhausen");
  expect(layout.layout_name).toBe("Eigene Aufteilung");
});

test("the real admin routes still need the password on the same server", async ({ request }) => {
  expect((await request.get("/api/admin/municipalities")).status()).toBe(401);
  expect((await request.get("/api/admin/municipalities", { headers: { Authorization: `Bearer ${ADMIN_PASSWORD}` } })).status()).toBe(200);
});

test("the start page also offers to watch a simulation of the chosen municipality", async ({ page }) => {
  await page.goto(`${DEMO_MULTI_URL}/#demo`);
  await page.getByTestId("village-choice").first().click();
  await page.getByTestId("watch-demo").click();
  await expect(page.getByTestId("show")).toHaveAttribute("data-ready", "true");
  await expect(page).toHaveURL(/#demo\/show\?municipality=\d+/);
});
