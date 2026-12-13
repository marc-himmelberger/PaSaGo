import { expect, test, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const ZOOM = 15; // the zoom the collection map opens with
// No real GPS: the browser's real Geolocation API answers with a fictional position set by Playwright.
const FICTIONAL_POSITION = { latitude: 47.0, longitude: 8.0, accuracy: 10 };

/** Screen position (Web Mercator, 512 px tiles) of a point, relative to the map center. */
function screenOf(page: Page, center: { lon: number; lat: number }, lon: number, lat: number) {
  const size = 512 * 2 ** ZOOM;
  const x = (l: number) => ((l + 180) / 360) * size;
  const y = (b: number) => {
    const s = Math.sin((b * Math.PI) / 180);
    return (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * size;
  };
  const viewport = page.viewportSize()!;
  return {
    x: viewport.width / 2 + x(lon) - x(center.lon),
    y: viewport.height / 2 + y(lat) - y(center.lat),
  };
}

test("changes and positions made offline are stored, shown as sync status without a count, and sent on reconnection; Collected wins (FR-38, FR-39)", async ({
  request,
  browser,
}) => {
  test.setTimeout(150_000);
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein ohne Netz" } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Nord", polygon: [[7.9998, 46.999], [8.0006, 46.999], [8.0006, 47.002], [7.9998, 47.002]] },
  });
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2027-06-15" } })
  ).json();

  async function window(nickname: string) {
    const context = await browser.newContext({
      baseURL: DEMO_URL,
      permissions: ["geolocation"],
      geolocation: FICTIONAL_POSITION,
    });
    const page = await context.newPage();
    await page.goto(collection.join_path);
    await page.getByTestId("nickname").fill(nickname);
    await page.getByRole("button", { name: "Beitreten" }).click();
    await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
    await expect(page.getByTestId("overall-progress")).toBeVisible();
    return { context, page };
  }
  const anna = await window("Anna");
  const ben = await window("Ben");

  // Anna drives a vehicle that shares its position; Ben only watches.
  await anna.page.getByTestId("new-vehicle").click();
  await anna.page.getByTestId("team-name").fill("Rote Raben");
  await anna.page.getByTestId("icon-owl").click();
  await anna.page.getByRole("button", { name: "Anlegen" }).click();
  await expect(anna.page.getByTestId("vehicle").filter({ hasText: "Rote Raben" })).toBeVisible();
  await anna.page.getByTestId("share-position").click();
  const raben = ben.page.getByTestId("position-entry").filter({ hasText: "Rote Raben" });
  await expect(raben).toContainText("live");

  const session = await anna.page.evaluate((key) => sessionStorage.getItem(key), `pasago-session-${collection.token}`);
  const view = await (
    await request.get(`/api/collections/${collection.token}`, { headers: { "X-Session": session! } })
  ).json();
  const center = view.collection_point as { lon: number; lat: number };
  const collected = async (page: Page) =>
    Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));
  const queued = (page: Page) =>
    page.evaluate(() =>
      Object.keys(localStorage)
        .filter((k) => k.startsWith("pasago-queue-"))
        .map((k) => localStorage.getItem(k)),
    );

  // Online: the status says so, and nothing waits.
  const status = anna.page.getByTestId("sync-status");
  await expect(status).toHaveAttribute("data-status", "online");
  expect(await queued(anna.page)).toHaveLength(0);

  // Anna loses the connection. The status says offline and shows no number.
  await anna.context.setOffline(true);
  await expect(status).toHaveAttribute("data-status", "offline");
  await expect(status).not.toContainText(/\d/);

  // She taps Hauptstrasse. It is stored on the device and shown to her at once.
  const tap = screenOf(anna.page, center, 8.0, 47.0004);
  await anna.page.mouse.click(tap.x, tap.y);
  await expect(anna.page.getByTestId("mark-feedback")).toContainText("gespeichert");
  await expect.poll(async () => (await queued(anna.page)).join("")).toContain("mark_collected");

  // Her vehicle keeps sending positions into the queue while the connection is gone.
  await expect.poll(async () => (await queued(anna.page)).join("")).toContain("recorded_ms");
  await expect(status).not.toContainText(/\d/);

  // Ben is online and still sees the piece Open: nothing reached the server.
  await ben.page.waitForTimeout(1500);
  expect(await collected(ben.page)).toBe(0);
  const viaServer = await (
    await request.get(`/api/collections/${collection.token}/progress`, { headers: { "X-Session": session! } })
  ).json();
  expect(viaServer.overall.collected_m).toBe(0);

  // The connection returns: the queue is sent without anyone doing anything.
  await anna.context.setOffline(false);
  await expect(status).toHaveAttribute("data-status", "online", { timeout: 20_000 });
  await expect.poll(async () => (await queued(anna.page)).join(""), { timeout: 20_000 }).not.toContain("mark_collected");

  // Collected wins: what Anna marked offline is Collected for Ben, who had left it Open.
  await expect.poll(() => collected(ben.page), { timeout: 20_000 }).toBeGreaterThan(99);
  const pieces = await (
    await request.get(`/api/collections/${collection.token}/pieces`, { headers: { "X-Session": session! } })
  ).json();
  const haupt = pieces.features.filter((f: { properties: { way: number } }) => f.properties.way === 1001);
  expect(haupt.length).toBeGreaterThan(0);
  for (const f of haupt) expect(f.properties.status).toBe("collected");

  // Her position is live for Ben again, and the queue is empty.
  await expect(raben).toContainText("live", { timeout: 15_000 });
  await expect.poll(async () => (await queued(anna.page)).length, { timeout: 15_000 }).toBe(0);

  // Marking the same street again from Ben's side (who saw it Open) does not undo anything.
  const again = screenOf(ben.page, center, 8.0, 47.0006);
  await ben.page.mouse.click(again.x, again.y);
  await expect(ben.page.getByTestId("mark-feedback")).toContainText("Hauptstrasse markiert");
  await ben.page.waitForTimeout(500);
  expect(await collected(ben.page)).toBeGreaterThan(99);
  expect(await collected(anna.page)).toBeGreaterThan(99);
});
