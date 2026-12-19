import { expect, test, type APIRequestContext } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { login, pointOnBox, type Box } from "../admin-helpers";

// Fictional Kreuzdorf (crates/server/tests/fixtures/musterhausen_crossroads.json): Mellingerstrasse runs
// east-west through the crossing at (8.001, 47.0005) and Bremgartenstrasse north-south. Each is split into two
// ways digitised in opposite directions (2001 east, 2002 west; 2003 north, 2004 south), 8 and 6 pieces each.
test.use({ baseURL: DEMO_URL });
test.describe.configure({ mode: "serial" });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const BOX: Box = { lonMin: 8.0, lonMax: 8.002, latMin: 47.0, latMax: 47.001 };
const CROSSING: [number, number] = [8.001, 47.0005];

async function municipality(request: APIRequestContext): Promise<number> {
  const list = async (): Promise<{ id: number; name: string }[]> =>
    (await request.get("/api/admin/municipalities", { headers: AUTH })).json();
  let m = (await list()).find((x) => x.name === "Kreuzdorf");
  if (!m) {
    await request.post("/api/admin/municipalities", { headers: AUTH, data: { osm_relation_id: 737373, name: "Kreuzdorf" } });
    m = (await list()).find((x) => x.name === "Kreuzdorf")!;
    await request.post(`/api/admin/municipalities/${m.id}/import`, { headers: AUTH });
  }
  return m.id;
}

async function layout(request: APIRequestContext, name: string) {
  const id = await municipality(request);
  const made = await (await request.post(`/api/admin/municipalities/${id}/layouts`, { headers: AUTH, data: { name } })).json();
  return { municipality: id, id: made.id as number };
}

type Piece = { way: number; index: number; street: string; area_id: number | null; left_area_id: number | null; right_area_id: number | null };
async function pieces(request: APIRequestContext, layoutId: number): Promise<Piece[]> {
  const detail = await (await request.get(`/api/admin/layouts/${layoutId}`, { headers: AUTH })).json();
  return detail.pieces.features.map((f: { properties: Piece }) => f.properties);
}

test("a whole street is assigned on all its ways, and a chosen side is the same side on every piece (Ganze Strasse wählen)", async ({ page, request }) => {
  const l = await layout(request, "Ganze Strasse");
  const area = async (name: string, polygon: number[][]) =>
    (await (await request.post(`/api/admin/layouts/${l.id}/areas`, { headers: AUTH, data: { name, polygon } })).json()).id as number;
  const nord = await area("Nord", [[7.999, 47.00052], [8.003, 47.00052], [8.003, 47.002], [7.999, 47.002]]);
  const sued = await area("Süd", [[7.999, 46.998], [8.003, 46.998], [8.003, 47.00048], [7.999, 47.00048]]);

  await login(page);
  await page.goto(`/#admin/gemeinde/${l.municipality}/aufteilung/${l.id}`);
  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");

  // A piece of the eastern way (2002), which runs west.
  await map.click({ position: await pointOnBox(map, BOX, 8.0016, 47.0005) });
  await expect(page.getByTestId("selected-piece")).toContainText("Mellingerstrasse");
  // One street of 16 pieces on two ways, though this way has only 8.
  await expect(page.getByTestId("piece-info")).toContainText("von 8 dieser Strasse");
  await expect(page.getByTestId("whole-street")).toContainText("16 Stücke");
  await expect(page.getByTestId("street-info")).toContainText("16 Stücke auf 2 Wegen");
  await page.getByTestId("whole-street").click();

  // Sides as seen along the selected piece (running west): right is north.
  await page.getByTestId("left-area").selectOption({ label: "Süd" });
  await page.getByTestId("right-area").selectOption({ label: "Nord" });
  await page.getByTestId("save-halves").click();
  await expect(page.getByTestId("editor-message")).toContainText("ganzen Strasse zugewiesen (16 Stücke)");

  const all = await pieces(request, l.id);
  const mellinger = all.filter((p) => p.street === "Mellingerstrasse");
  expect(mellinger).toHaveLength(16);
  for (const p of mellinger) {
    // Way 2002 runs west (north is right), way 2001 runs east (north is left): the same physical side.
    const [north, south] = p.way === 2002 ? [p.right_area_id, p.left_area_id] : [p.left_area_id, p.right_area_id];
    expect([north, south], `${p.way}/${p.index}`).toEqual([nord, sued]);
  }
  // The other border street is untouched.
  expect(all.filter((p) => p.street === "Bremgartenstrasse").every((p) => p.left_area_id === null && p.right_area_id === null)).toBe(true);

  // The whole street can also be given to one area and excluded.
  await page.getByTestId("target-area").selectOption({ label: "Nord" });
  await page.getByRole("button", { name: "Stück zuweisen" }).click();
  await expect(page.getByTestId("editor-message")).toContainText("Ganze Strasse zugewiesen (16 Stücke)");
  const whole = (await pieces(request, l.id)).filter((p) => p.street === "Mellingerstrasse");
  expect(whole.every((p) => p.area_id === nord && p.left_area_id === null)).toBe(true);
  await page.getByTestId("marking-choice").selectOption("not_relevant");
  await page.getByTestId("save-marking").click();
  await expect(page.getByTestId("editor-message")).toContainText("Ausgeschlossen");
  await expect(map).toHaveAttribute("data-excluded", "16");
});

test("the admin draws areas along the border streets: points snap, the route follows the streets, halves go to both areas", async ({ page, request }) => {
  const l = await layout(request, "Grenzstrassen");
  await login(page);
  await page.goto(`/#admin/gemeinde/${l.municipality}/aufteilung/${l.id}`);
  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");
  const click = async (lon: number, lat: number) => map.click({ position: await pointOnBox(map, BOX, lon, lat) });

  // Südwest: west end of Mellingerstrasse, the crossing, south end of Bremgartenstrasse (all on streets), then a free corner.
  await page.getByRole("button", { name: "Gebiet zeichnen" }).click();
  await click(8.0, 47.0005);
  await click(...CROSSING);
  await expect(page.getByTestId("draft-kinds")).toContainText("2 auf Strasse, 0 frei");
  await click(8.001, 47.0);
  // A click away from every street stays free.
  await click(7.9999, 47.00005);
  await expect(page.getByTestId("draft-points")).toHaveText("4 Punkte");
  await expect(page.getByTestId("draft-kinds")).toContainText("3 auf Strasse, 1 frei");
  // 8 pieces west of the crossing, 6 south of it: 14 border pieces, the other side has no area yet.
  await expect(page.getByTestId("border-preview")).toContainText("Grenzstücke: 14");
  await expect(page.getByTestId("border-preview")).toContainText("Mellingerstrasse (8)");
  await expect(page.getByTestId("border-preview")).toContainText("Bremgartenstrasse (6)");
  await expect(page.getByTestId("border-preview")).toContainText("kein Gebiet (14)");
  // With snapping switched off a click right on a street stays a free point.
  await page.getByTestId("undo-point").click();
  await expect(page.getByTestId("draft-points")).toHaveText("3 Punkte");
  await page.getByTestId("force-free").click();
  await click(8.0004, 47.0005); // (a press on a point already set would move it)
  await expect(page.getByTestId("draft-kinds")).toContainText("3 auf Strasse, 1 frei");
  await page.getByTestId("undo-point").click();
  await click(7.9999, 47.00005);
  await expect(page.getByTestId("draft-kinds")).toContainText("3 auf Strasse, 1 frei");
  await page.getByTestId("snap-on").click();
  await page.getByTestId("undo-point").click();
  await click(7.9999, 47.00005);
  await expect(page.getByTestId("draft-kinds")).toContainText("3 auf Strasse, 1 frei");

  // A point already set can be moved: drag the free corner onto Bremgartenstrasse, it snaps; drag it back, it is free again.
  const box = (await map.boundingBox())!;
  const drag = async (from: [number, number], to: [number, number]) => {
    const a = await pointOnBox(map, BOX, from[0], from[1]);
    const b = await pointOnBox(map, BOX, to[0], to[1]);
    await page.mouse.move(box.x + a.x, box.y + a.y);
    await page.mouse.down();
    await page.mouse.move(box.x + b.x, box.y + b.y, { steps: 8 });
    await page.mouse.up();
  };
  await drag([7.9999, 47.00005], [8.001, 47.0003]);
  await expect(page.getByTestId("draft-points")).toHaveText("4 Punkte");
  await expect(page.getByTestId("draft-kinds")).toContainText("4 auf Strasse, 0 frei");
  await page.getByTestId("force-free").click();
  await drag([8.001, 47.0003], [7.9999, 47.00005]);
  await expect(page.getByTestId("draft-points")).toHaveText("4 Punkte");
  await expect(page.getByTestId("draft-kinds")).toContainText("3 auf Strasse, 1 frei");
  await page.getByTestId("snap-on").click();
  await page.getByTestId("area-name").fill("Südwest");
  await page.getByRole("button", { name: "Gebiet speichern" }).click();
  await expect(page.getByTestId("area")).toHaveCount(1);
  await expect(page.getByTestId("editor-message")).toContainText("14 Grenzstücke");

  let all = await pieces(request, l.id);
  const west = all.filter((p) => p.way === 2001);
  const south = all.filter((p) => p.way === 2003);
  expect(west).toHaveLength(8);
  expect(south).toHaveLength(6);
  const sw = (await (await request.get(`/api/admin/layouts/${l.id}`, { headers: AUTH })).json()).areas[0].id;
  // 2001 runs east: south is right. 2003 runs north: west is left.
  expect(west.every((p) => p.right_area_id === sw && p.left_area_id === null && p.area_id === null)).toBe(true);
  expect(south.every((p) => p.left_area_id === sw && p.right_area_id === null)).toBe(true);
  // The street across the area lies inside it.
  expect(all.filter((p) => p.street === "Seeweg").every((p) => p.area_id === sw)).toBe(true);

  // Nordost along the other halves of the east and north arms: its sides fill the free halves of the crossing arms.
  await page.getByRole("button", { name: "Gebiet zeichnen" }).click();
  await click(8.002, 47.0005);
  await click(...CROSSING);
  await click(8.001, 47.001);
  await click(8.0019, 47.00095);
  await expect(page.getByTestId("border-preview")).toContainText("Grenzstücke: 14");
  await page.getByTestId("area-name").fill("Nordost");
  await page.getByRole("button", { name: "Gebiet speichern" }).click();
  await expect(page.getByTestId("area")).toHaveCount(2);
  all = await pieces(request, l.id);
  const ne = (await (await request.get(`/api/admin/layouts/${l.id}`, { headers: AUTH })).json()).areas[1].id;
  // 2002 runs west: north is right. 2004 runs south: east is left.
  expect(all.filter((p) => p.way === 2002).every((p) => p.right_area_id === ne && p.left_area_id === null)).toBe(true);
  expect(all.filter((p) => p.way === 2004).every((p) => p.left_area_id === ne && p.right_area_id === null)).toBe(true);
  expect(all.filter((p) => p.street === "Bergweg").every((p) => p.area_id === ne)).toBe(true);
  // The border of the saved area is stored with its points (restore).
  const saved = (await (await request.get(`/api/admin/layouts/${l.id}`, { headers: AUTH })).json()).areas[0];
  expect(saved.border.map((v: { snapped: boolean }) => v.snapped)).toEqual([true, true, true, false]);
});

test("a saved area can be opened again, its points changed, and the area is replaced", async ({ page, request }) => {
  const l = await layout(request, "Grenze bearbeiten");
  const border = [
    { lon: 8.0, lat: 47.0005, snapped: true },
    { lon: CROSSING[0], lat: CROSSING[1], snapped: true },
    { lon: 8.001, lat: 47.0, snapped: true },
    { lon: 7.9999, lat: 47.00005, snapped: false },
  ];
  const made = await request.post(`/api/admin/layouts/${l.id}/areas`, { headers: AUTH, data: { name: "Südwest", border } });
  expect(made.ok()).toBe(true);

  await login(page);
  await page.goto(`/#admin/gemeinde/${l.municipality}/aufteilung/${l.id}`);
  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");
  await page.getByTestId("edit-border").click();
  await expect(page.getByTestId("draft-points")).toHaveText("4 Punkte");
  await expect(page.getByTestId("area-name")).toHaveValue("Südwest");
  // The free corner goes; the border closes over the streets between the three snapped points.
  await page.getByTestId("undo-point").click();
  await expect(page.getByTestId("draft-points")).toHaveText("3 Punkte");
  await page.getByRole("button", { name: "Änderung speichern" }).click();
  await expect(page.getByTestId("editor-message")).toContainText("gespeichert");
  await expect(page.getByTestId("area")).toHaveCount(1);
  const detail = await (await request.get(`/api/admin/layouts/${l.id}`, { headers: AUTH })).json();
  expect(detail.areas).toHaveLength(1);
  expect(detail.areas[0].name).toBe("Südwest");
  expect(detail.areas[0].border).toHaveLength(3);
});

test("an area saved as a plain polygon opens with its corners as points and can be changed", async ({ page, request }) => {
  const l = await layout(request, "Fläche bearbeiten");
  const polygon = [
    [7.998, 46.998],
    [8.002, 46.998],
    [8.002, 47.002],
    [7.998, 47.002],
  ];
  const made = await request.post(`/api/admin/layouts/${l.id}/areas`, { headers: AUTH, data: { name: "Fläche", polygon } });
  expect(made.ok()).toBe(true);

  await login(page);
  await page.goto(`/#admin/gemeinde/${l.municipality}/aufteilung/${l.id}`);
  await expect(page.getByTestId("editor-map")).toHaveAttribute("data-ready", "true");
  await page.getByTestId("edit-border").click();
  await expect(page.getByTestId("draft-points")).toHaveText("4 Punkte");
  await page.getByTestId("undo-point").click();
  await expect(page.getByTestId("draft-points")).toHaveText("3 Punkte");
  await page.getByRole("button", { name: "Änderung speichern" }).click();
  await expect(page.getByTestId("editor-message")).toContainText("gespeichert");
  const detail = await (await request.get(`/api/admin/layouts/${l.id}`, { headers: AUTH })).json();
  expect(detail.areas).toHaveLength(1);
  expect(detail.areas[0].name).toBe("Fläche");
  expect(detail.areas[0].border).toHaveLength(3);
});
