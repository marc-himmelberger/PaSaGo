import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { closeMenu, openMenu, showOnMap } from "../helpers";

test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

/** Back on the history page after "Auf der Karte zeigen" (it is open again or, if not, reopened). */
async function backToHistory(page: Page) {
  if (!(await page.getByTestId("sheet-history").isVisible())) await openMenu(page, "history");
}

async function collection(request: APIRequestContext, name: string, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name } })
  ).json();
  return await (await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })).json();
}

const pieces = (indices: number[]) => indices.map((index) => ({ way: 1001, index }));

test("an undone action can be repeated, undone again and repeated, also with a second participant and offline (FR-33, redo)", async ({
  request,
  browser,
}) => {
  test.setTimeout(150_000);
  const c = await collection(request, "Verein fuer das Wiederholen", "2027-07-01");
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport: { width: 360, height: 640 }, hasTouch: true });
  const anna = await context.newPage();
  await anna.goto(c.join_path);
  await anna.getByTestId("nickname").fill("Anna");
  await anna.getByRole("button", { name: "Beitreten" }).click();
  await expect(anna.getByTestId("map")).toHaveAttribute("data-pieces", /^[1-9]/);
  const session = (await anna.evaluate((key) => localStorage.getItem(key), `pasago-session-${c.token}`))!;
  const ben = (await (await request.post(`/api/join/${c.token}`, { data: { nickname: "Ben" } })).json()).session as string;
  const send = (who: string, data: object) =>
    request.post(`/api/collections/${c.token}/operations`, { headers: { "X-Session": who }, data });
  const collectedPieces = async () => {
    const body = await (await request.get(`/api/collections/${c.token}/pieces`, { headers: { "X-Session": session } })).json();
    return (body.features as { properties: { way: number; index: number; status: string } }[])
      .filter((f) => f.properties.way === 1001 && f.properties.status === "collected")
      .map((f) => f.properties.index)
      .sort((a, b) => a - b);
  };

  expect((await send(session, { id: "a1", type: "mark_collected", pieces: pieces([0, 1, 2, 3]) })).ok()).toBeTruthy();
  await openMenu(anna, "history");
  const entry = anna.getByTestId("history-entry");
  await expect(entry).toHaveCount(1);
  await expect(anna.getByTestId("redo")).toHaveCount(0);

  // Undo: the entry shows its state and a Wiederholen button of at least 44 px.
  await anna.getByTestId("undo").click();
  await expect(entry).toHaveAttribute("data-undone", "true");
  await expect(anna.getByTestId("history-outcome")).toContainText("Rückgängig gemacht: 4 Stücke");
  const redo = anna.getByTestId("redo");
  await expect(redo).toHaveText("Wiederholen");
  const box = (await redo.boundingBox())!;
  expect(box.height).toBeGreaterThanOrEqual(44);
  expect(box.width).toBeGreaterThanOrEqual(44);
  await anna.screenshot({ path: "/tmp/claude-1000/-home-marc-pasago/1e973b7d-cbbe-4972-ab4a-f1f6dfad68ef/scratchpad/redo-history-undone-360x640.png" });
  // The focus keeps working for an undone entry.
  await showOnMap(anna, "Hauptstrasse, 40 m");
  await backToHistory(anna);

  // Wiederholen: the entry is normal again, same place; a toast offers one-tap Rückgängig.
  await anna.getByTestId("redo").click();
  await expect(entry).toHaveAttribute("data-undone", "false");
  await expect(anna.getByTestId("redo-toast")).toContainText("Wiederholt: 4 Stücke");
  await expect(anna.getByTestId("undo")).toBeVisible();
  await expect(anna.getByTestId("history-entry")).toHaveCount(1);
  await expect.poll(collectedPieces).toEqual([0, 1, 2, 3]);
  await anna.screenshot({ path: "/tmp/claude-1000/-home-marc-pasago/1e973b7d-cbbe-4972-ab4a-f1f6dfad68ef/scratchpad/redo-history-redone-360x640.png" });
  await showOnMap(anna, "Hauptstrasse, 40 m");
  await backToHistory(anna);

  // The toast's Rückgängig takes it back again; Wiederholen once more.
  await anna.getByTestId("toast-action").click();
  await expect(entry).toHaveAttribute("data-undone", "true");
  await expect.poll(collectedPieces).toEqual([]);
  await anna.getByTestId("redo").click();
  await expect(entry).toHaveAttribute("data-undone", "false");
  await expect.poll(collectedPieces).toEqual([0, 1, 2, 3]);

  // Second participant: Ben cannot redo Anna's action, and a piece he collected meanwhile is skipped.
  await anna.getByTestId("undo").click();
  await expect(entry).toHaveAttribute("data-undone", "true");
  expect((await send(ben, { id: "b-redo", type: "redo", target: "a1" })).status()).toBe(422);
  expect((await send(ben, { id: "b1", type: "mark_collected", pieces: pieces([1]) })).ok()).toBeTruthy();
  await anna.getByTestId("redo").click();
  await expect(anna.getByTestId("redo-toast")).toContainText("Wiederholt: 3 Stücke, 1 übersprungen, weil inzwischen verändert");
  await expect(anna.getByTestId("undo-feedback")).toContainText("1 übersprungen");
  await expect.poll(collectedPieces).toEqual([0, 1, 2, 3]);
  // Undoing it again leaves Ben's piece alone.
  await anna.getByTestId("undo").click();
  await expect.poll(collectedPieces).toEqual([1]);

  // Offline: Wiederholen is queued and arrives on reconnection.
  await context.setOffline(true);
  await anna.getByTestId("redo").click();
  await expect(anna.getByTestId("redo-toast")).toContainText("gespeichert");
  await context.setOffline(false);
  // The History lists what the server confirmed: the entry turns normal once it arrived.
  await expect(entry).toHaveAttribute("data-undone", "false", { timeout: 30_000 });
  await expect.poll(collectedPieces, { timeout: 30_000 }).toEqual([0, 1, 2, 3]);
  await closeMenu(anna);

  // Closed: an undone entry offers no Wiederholen and the server refuses it.
  await openMenu(anna, "history");
  await anna.getByTestId("undo").click();
  await expect(entry).toHaveAttribute("data-undone", "true");
  await request.post(`/api/admin/collections/${c.id}/close`, { headers: AUTH });
  await expect(anna.getByTestId("closed-banner")).toBeVisible({ timeout: 10_000 });
  await expect(anna.getByTestId("redo")).toHaveCount(0);
  expect((await send(session, { id: "late-redo", type: "redo", target: "a1" })).status()).toBe(403);
});
