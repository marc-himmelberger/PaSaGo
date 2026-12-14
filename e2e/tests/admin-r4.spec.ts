import { expect, test } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { confirmDialog, login, openMunicipality, pointOn } from "../admin-helpers";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

test("a tap near a street selects the nearest piece (hit rate at the default zoom)", async ({ page, request }) => {
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  await municipality.getByTestId("layout-new-name").fill("Treffer");
  await municipality.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();
  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");

  const layouts = await (await request.get("/api/admin/municipalities/1/layouts", { headers: AUTH })).json();
  const id = layouts.find((l: { name: string }) => l.name === "Treffer").id;
  const detail = await (await request.get(`/api/admin/layouts/${id}`, { headers: AUTH })).json();
  const pieces = detail.pieces.features as {
    properties: { street: string; index: number };
    geometry: { coordinates: [number, number][] };
  }[];
  expect(pieces.length).toBe(24);

  let hits = 0;
  let n = 0;
  for (const [i, piece] of pieces.entries()) {
    const [a, b] = [piece.geometry.coordinates[0], piece.geometry.coordinates.at(-1)!];
    const [pa, pb] = [await pointOn(map, a[0], a[1]), await pointOn(map, b[0], b[1])];
    const [mx, my] = [(pa.x + pb.x) / 2, (pa.y + pb.y) / 2];
    // Tap points near the street: up to 6 px beside the line and 30 % of the piece along it.
    const [dx, dy] = [pb.x - pa.x, pb.y - pa.y];
    const len = Math.hypot(dx, dy) || 1;
    const side = (i % 2 === 0 ? 1 : -1) * (2 + (i % 3) * 2);
    const along = ((i % 5) - 2) * 0.1 * len;
    const position = { x: mx + (-dy / len) * side + (dx / len) * along, y: my + (dx / len) * side + (dy / len) * along };
    await map.click({ position });
    const text = (await page.getByTestId("selected-piece").textContent()) ?? "";
    n++;
    if (text.includes(piece.properties.street ?? "(ohne Name)") && text.endsWith(`#${piece.properties.index}`)) hits++;
    else console.log(`miss: wanted ${piece.properties.street} #${piece.properties.index} at ${JSON.stringify(position)}, got "${text}"`);
  }
  console.log(`hit rate ${hits}/${n}`);
  expect(hits / n).toBeGreaterThanOrEqual(0.9);

  // Stepping along the street and selecting the whole street.
  await map.click({ position: await pointOn(map, 8.0, 47.00045) });
  const before = await page.getByTestId("selected-piece").textContent();
  await page.getByTestId("next-piece").click();
  await expect(page.getByTestId("selected-piece")).not.toHaveText(before!);
  await page.getByTestId("prev-piece").click();
  await expect(page.getByTestId("selected-piece")).toHaveText(before!);
  await expect(page.getByTestId("piece-info")).toContainText("von 10 dieser Strasse");
  await page.getByTestId("whole-street").click();
  if (process.env.R4_SHOTS) await page.screenshot({ path: `${process.env.R4_SHOTS}/editor-selected.png` });
});

test("layout names stay unique and the editor message can be closed", async ({ page }) => {
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  for (const name of ["Zwilling", "Zwilling"]) {
    await municipality.getByTestId("layout-new-name").fill(name);
    await municipality.getByRole("button", { name: "Gebietsaufteilung anlegen" }).click();
    await expect(page.getByTestId("editor-map")).toHaveAttribute("data-ready", "true");
    await page.getByRole("button", { name: "Schliessen" }).click();
  }
  const names = municipality.getByTestId("layout-name").filter({ hasText: "Zwilling" });
  await expect(names).toHaveText(["Zwilling", "Zwilling (2)"]);
});

test("reopening a collection never defaults to a moment that closes it at once", async ({ page, request }) => {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: "Verein fuer Wiederoeffnen" } })
  ).json();
  const future = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2099-06-02" } })
  ).json();
  await request.post(`/api/admin/collections/${future.id}/close`, { headers: AUTH });

  // Server: a closing day that is over is refused with a message.
  const refused = await request.put(`/api/admin/collections/${future.id}/closing`, { headers: AUTH, data: { until_day: "2020-01-02" } });
  expect(refused.status()).toBe(400);
  expect(await refused.text()).toContain("already over");

  await login(page);
  await page.goto(`/#admin/sammlung/${future.id}`);
  await expect(page.getByTestId("collection-state")).toHaveText("Geschlossen");
  // The collection's own day, not today.
  await expect(page.getByTestId("closing-day")).toHaveValue("2099-06-02");
  await page.getByTestId("reopen").click();
  await expect(page.getByTestId("closing-text")).toContainText("03.06.2099, 00:00 Uhr");

  // A day that is over cannot be chosen: the button stays disabled (a collection of a past day cannot be
  // created any more, so only a day typed in by hand gets there).
  await page.getByTestId("close-now").click();
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await page.getByTestId("closing-day").fill("2020-01-05");
  await expect(page.getByTestId("reopen")).toBeDisabled();
});
