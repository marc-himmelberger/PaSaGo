import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { drawArea, login, openMunicipality, pointOn, confirmDialog } from "../admin-helpers";

// Usability of the Platform Admin pages (success criterion 1): collection day and point, join link,
// confirmations, overview, touch targets, tablet drawing. Runs on the server with the demo municipality.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const AREAS = [
  ["Nord", 7.9998, 8.0006],
  ["Süd", 8.0006, 8.004],
] as const;

/** A layout of the demo municipality; with `areas` it has the two areas Nord and Süd. */
async function layoutOf(request: APIRequestContext, name: string, areas = true) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name } })
  ).json();
  if (areas) {
    for (const [areaName, w, e] of AREAS) {
      await request.post(`/api/admin/layouts/${layout.id}/areas`, {
        headers: AUTH,
        data: { name: areaName, polygon: [[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]] },
      });
    }
  }
  return layout as { id: number; name: string };
}

async function today(request: APIRequestContext): Promise<string> {
  return (await (await request.get("/api/admin/today", { headers: AUTH })).json()).day;
}

test("the collection day starts as today in Swiss time, and a past day is warned about and refused (M1)", async ({
  page,
  request,
}) => {
  const layout = await layoutOf(request, "Verein fuer Tage");
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  await municipality.getByTestId("new-collection").click();

  const day = page.getByTestId("collection-day");
  await expect(day).toHaveValue(await today(request));
  await page.getByTestId("collection-layout").selectOption({ label: layout.name });
  await expect(page.getByTestId("past-warning")).toHaveCount(0);

  await day.fill("2020-01-01");
  await expect(page.getByTestId("past-warning")).toContainText("Vergangenheit");
  await expect(page.getByRole("button", { name: "Sammlung anlegen" })).toBeDisabled();
  await day.fill("2099-01-01");
  await expect(page.getByTestId("past-warning")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Sammlung anlegen" })).toBeEnabled();

  // The server refuses it too, with a reason.
  const refused = await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2020-01-01" } });
  expect(refused.status()).toBe(422);
  expect((await refused.json()).rejected).toBe("day_in_past");
});

test("the collection point is placed by tapping the map and sent to the server (M2)", async ({ page, request }) => {
  const layout = await layoutOf(request, "Verein fuer den Sammelplatz");
  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  await municipality.getByTestId("new-collection").click();
  await page.getByTestId("collection-layout").selectOption({ label: layout.name });

  const map = page.getByTestId("point-map");
  await expect(map).toHaveAttribute("data-ready", "true");
  await expect(map).toHaveAttribute("data-tapped", "false");
  await expect(page.getByTestId("point-text")).toContainText("Standard");
  await expect(page.locator(".point-marker")).toBeVisible();
  const standard = await map.getAttribute("data-point");

  await map.click({ position: { x: 150, y: 120 } });
  await expect(map).toHaveAttribute("data-tapped", "true");
  const chosen = (await map.getAttribute("data-point"))!;
  expect(chosen).not.toBe(standard);
  await expect(page.getByTestId("point-text")).toContainText("Sammelplatz gesetzt");

  await page.getByRole("button", { name: "Sammlung anlegen" }).click();
  await expect(page.getByTestId("collection-overview")).toBeVisible();
  const id = Number(new URL(page.url()).hash.split("/").pop());
  const all = await (await request.get("/api/admin/collections", { headers: AUTH })).json();
  const created = all.find((c: { id: number }) => c.id === id);
  const [lon, lat] = chosen.split(",").map(Number);
  expect(created.collection_point[0]).toBeCloseTo(lon, 5);
  expect(created.collection_point[1]).toBeCloseTo(lat, 5);
});

test("the join link can be copied, shared and scanned, and is shown large (M3)", async ({ browser, request }) => {
  const layout = await layoutOf(request, "Verein fuer den Link");
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2099-07-01" } })
  ).json();
  const context = await browser.newContext({ baseURL: DEMO_URL, permissions: ["clipboard-read", "clipboard-write"] });
  // This browser has no share sheet; fake one that records what it was given.
  await context.addInitScript(() => {
    (navigator as unknown as { share: (d: unknown) => Promise<void> }).share = async (d) => {
      (window as unknown as { shared: unknown }).shared = d;
    };
  });
  const page = await context.newPage();
  await login(page);
  await page.goto(`/#admin/sammlung/${collection.id}`);

  const link = page.getByTestId("join-link");
  await expect(link).toHaveText(`${DEMO_URL}${collection.join_path}`);

  await page.getByTestId("copy-link").click();
  await expect(page.getByTestId("copy-link")).toHaveText("Link kopiert");
  await expect(page.getByTestId("message")).toHaveText("Link kopiert");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(`${DEMO_URL}${collection.join_path}`);

  await page.getByTestId("share-link").click();
  expect(await page.evaluate(() => (window as unknown as { shared: { url: string } }).shared.url)).toBe(
    `${DEMO_URL}${collection.join_path}`,
  );

  const qr = page.getByTestId("join-qr").getByTestId("qr-code");
  await expect(qr).toBeVisible();
  expect(Number(await qr.getAttribute("data-modules"))).toBeGreaterThan(20);

  await page.getByTestId("show-big").click();
  const big = page.getByTestId("join-big");
  await expect(big).toBeVisible();
  await expect(big.getByTestId("qr-code")).toBeVisible();
  await expect(big).toContainText(collection.join_path);
  const box = (await big.getByTestId("qr-code").boundingBox())!;
  expect(box.width).toBeGreaterThan(400);
  await page.keyboard.press("Escape");
  await expect(big).toBeHidden();
  await context.close();
});

test("deleting an area or a layout asks first (M6)", async ({ page, request }) => {
  const layout = await layoutOf(request, "Verein fuer das Loeschen");
  await login(page);
  await page.goto(`/#admin/gemeinde/1/aufteilung/${layout.id}`);
  await expect(page.getByTestId("editor-map")).toHaveAttribute("data-ready", "true");
  const areas = page.getByTestId("area");
  await expect(areas).toHaveCount(2);

  await page.getByRole("button", { name: "Gebiet «Nord» löschen" }).click();
  const dialog = confirmDialog(page);
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("Gebiet «Nord» löschen?");
  await dialog.getByRole("button", { name: "Abbrechen" }).click();
  await expect(dialog).toBeHidden();
  await expect(areas).toHaveCount(2);

  await page.getByRole("button", { name: "Gebiet «Nord» löschen" }).click();
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await expect(areas).toHaveCount(1);
  await expect(areas.first()).toContainText("Süd");

  await page.getByRole("button", { name: "Schliessen" }).click();
  const row = page.getByTestId("layout").filter({ hasText: layout.name });
  await row.getByRole("button", { name: "Löschen" }).click();
  await expect(dialog).toContainText("Bestehende Sammlungen bleiben unverändert");
  await dialog.getByRole("button", { name: "Abbrechen" }).click();
  await expect(row).toHaveCount(1);
  await row.getByRole("button", { name: "Löschen" }).click();
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await expect(row).toHaveCount(0);
});

test("the overview of a collection shows progress, vehicles, participants and closing, and closing asks first (M7, M8)", async ({
  page,
  request,
}) => {
  const layout = await layoutOf(request, "Verein fuer die Uebersicht");
  const collection = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2099-06-01" } })
  ).json();
  const join = async (nickname: string) =>
    (await (await request.post(`/api/join/${collection.token}`, { data: { nickname } })).json()).session as string;
  const anna = await join("Anna");
  await join("Ben");
  const as = { "X-Session": anna };
  await request.post(`/api/collections/${collection.token}/operations`, {
    headers: as,
    data: { id: "v1", type: "create_vehicle", team_name: "Raben", icon: "owl" },
  });
  const pieces = await (await request.get(`/api/collections/${collection.token}/pieces`, { headers: as })).json();
  await request.post(`/api/collections/${collection.token}/operations`, {
    headers: as,
    data: {
      id: "m1",
      type: "mark_collected",
      pieces: pieces.features.slice(0, 5).map((f: { properties: { way: number; index: number } }) => ({
        way: f.properties.way,
        index: f.properties.index,
      })),
    },
  });
  const progress = await (await request.get(`/api/collections/${collection.token}/progress`, { headers: as })).json();

  await login(page);
  await page.goto(`/#admin/sammlung/${collection.id}`);
  const overall = page.getByTestId("progress-overall");
  await expect(overall).toHaveAttribute("data-collected-m", String(Math.round(progress.overall.collected_m)));
  await expect(overall).toHaveAttribute("data-open-m", String(Math.round(progress.overall.open_m)));
  await expect(overall).toHaveAttribute("data-total-m", String(Math.round(progress.overall.total_m)));
  expect(progress.overall.collected_m).toBeGreaterThan(0);
  await expect(page.getByTestId("progress-area")).toHaveCount(2);
  await expect(page.getByTestId("participant-count")).toHaveText("2");
  await expect(page.getByTestId("participants")).toHaveText("Anna, Ben");
  await expect(page.getByTestId("vehicle")).toHaveCount(1);
  await expect(page.getByTestId("vehicle")).toContainText("Raben");
  await expect(page.getByTestId("overview-map")).toHaveAttribute("data-pieces", "24");
  await expect(page.getByTestId("closing-text")).toContainText("Schliesst automatisch am 02.06.2099, 00:00 Uhr");

  // Closing asks first; "Abbrechen" changes nothing.
  await page.getByTestId("close-now").click();
  await expect(confirmDialog(page)).toContainText("Sammlung jetzt beenden?");
  await page.getByRole("button", { name: "Abbrechen" }).click();
  await expect(page.getByTestId("collection-state")).toHaveText("Offen");
  await page.getByTestId("close-now").click();
  await confirmDialog(page).getByTestId("confirm-yes").click();
  await expect(page.getByTestId("collection-state")).toHaveText("Geschlossen");
  await expect(page.getByTestId("closing-text")).toContainText("Geschlossen seit");
  await expect(page.getByTestId("close-now")).toHaveCount(0);

  // Reopen until the end of a later day: this collection's own date.
  await page.getByTestId("closing-day").fill("2099-06-03");
  await page.getByTestId("reopen").click();
  await expect(page.getByTestId("collection-state")).toHaveText("Offen");
  await expect(page.getByTestId("closing-text")).toContainText("04.06.2099, 00:00 Uhr");
  await page.getByTestId("close-default").click();
  await expect(page.getByTestId("closing-text")).toContainText("automatisch am 02.06.2099");
});

test("collections are listed newest first with state chips (M8)", async ({ page, request }) => {
  const layout = await layoutOf(request, "Verein fuer die Liste", false);
  const days = [await today(request), "2099-08-01", "2099-08-03", "2099-08-02"];
  const ids: number[] = [];
  for (const day of days) {
    const c = await (await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })).json();
    ids.push(c.id);
  }
  await request.post(`/api/admin/collections/${ids[2]}/close`, { headers: AUTH });

  await login(page);
  const municipality = await openMunicipality(page, "Musterhausen");
  const rows = municipality.getByTestId("collection").filter({ hasText: layout.name });
  await expect(rows).toHaveCount(4);
  await expect(rows.nth(0)).toContainText("03.08.2099");
  await expect(rows.nth(1)).toContainText("02.08.2099");
  await expect(rows.nth(2)).toContainText("01.08.2099");
  await expect(rows.nth(0).getByTestId("collection-state")).toHaveText("Geschlossen");
  await expect(rows.nth(1).getByTestId("collection-state")).toHaveText("Offen");
  await expect(rows.nth(3).getByTestId("collection-today")).toHaveText("Heute");
  await expect(rows.nth(0).getByTestId("collection-today")).toHaveCount(0);
});

test("an expired session leads back to the login with a message, and logging out works", async ({ page }) => {
  await login(page);
  await page.route("**/api/admin/**", (route) => route.fulfill({ status: 401 }));
  await page.goto("/#admin/gemeinde/1");
  await expect(page.getByTestId("message")).toContainText("Deine Sitzung ist abgelaufen");
  await expect(page.getByTestId("password")).toBeVisible();

  await page.unroute("**/api/admin/**");
  await page.getByTestId("password").fill(ADMIN_PASSWORD);
  await page.getByRole("button", { name: "Anmelden" }).click();
  await page.getByTestId("logout").click();
  await expect(page.getByTestId("password")).toBeVisible();
});

test.describe("on a tablet in portrait, with touch", () => {
  test.use({ viewport: { width: 820, height: 1180 }, hasTouch: true });

  // Everything the admin can tap or type into must be at least 44 px high and wide. Text links inside a
  // sentence (the OpenStreetMap attribution) are exempt, as in WCAG 2.5.8.
  async function tooSmall(page: Page): Promise<string[]> {
    return page.evaluate(() => {
      const found: string[] = [];
      const selector = ".btn, button, select, input:not([type=file]), .crumbs a, .topbar a";
      for (const el of document.querySelectorAll<HTMLElement>(selector)) {
        if (el.closest(".sr-only, dialog:not([open]), .attribution") || el.classList.contains("sr-only")) continue;
        const r = el.getBoundingClientRect();
        if (r.width === 0 || r.height === 0 || getComputedStyle(el).visibility === "hidden") continue;
        if (r.height < 43.5 || r.width < 43.5) {
          found.push(`${el.tagName.toLowerCase()} "${(el.textContent || el.getAttribute("aria-label") || "").trim().slice(0, 30)}" ${Math.round(r.width)}x${Math.round(r.height)}`);
        }
      }
      return found;
    });
  }

  test("all visible controls of the admin screens are at least 44 px (M4)", async ({ page, request }) => {
    const layout = await layoutOf(request, "Verein fuer Touch");
    const collection = await (
      await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day: "2099-09-01" } })
    ).json();
    await login(page);
    expect(await tooSmall(page), "home").toEqual([]);

    await openMunicipality(page, "Musterhausen");
    await expect(page.getByTestId("layout").first()).toBeVisible();
    expect(await tooSmall(page), "municipality").toEqual([]);

    await page.goto("/#admin/gemeinde/1/sammlung-neu");
    await expect(page.getByTestId("point-map")).toHaveAttribute("data-ready", "true");
    expect(await tooSmall(page), "new collection").toEqual([]);

    await page.goto(`/#admin/sammlung/${collection.id}`);
    await expect(page.getByTestId("overview-map")).toHaveAttribute("data-ready", "true");
    await page.getByTestId("action-log-toggle").click();
    expect(await tooSmall(page), "overview").toEqual([]);

    await page.goto(`/#admin/gemeinde/1/aufteilung/${layout.id}`);
    const map = page.getByTestId("editor-map");
    await expect(map).toHaveAttribute("data-ready", "true");
    expect(await tooSmall(page), "editor").toEqual([]);
    await map.tap({ position: await pointOn(map, 8.0004, 47.00008) });
    await expect(page.getByTestId("selected-piece")).toContainText("Kurzgasse");
    expect(await tooSmall(page), "editor with a piece selected").toEqual([]);
    await page.getByRole("button", { name: "Auswahl aufheben" }).click();
    await page.getByRole("button", { name: "Gebiet zeichnen" }).click();
    expect(await tooSmall(page), "editor while drawing").toEqual([]);

    await page.goto("/#admin/diagnose");
    await expect(page.getByTestId("diagnostics")).toBeVisible();
    expect(await tooSmall(page), "diagnostics").toEqual([]);
  });

  test("a vertex tapped right at the corner of the map is not lost, and the last vertex can be undone (M6)", async ({
    page,
    request,
  }) => {
    const layout = await layoutOf(request, "Verein fuer Ecken", false);
    await login(page);
    await page.goto(`/#admin/gemeinde/1/aufteilung/${layout.id}`);
    const map = page.getByTestId("editor-map");
    await expect(map).toHaveAttribute("data-ready", "true");
    // The attribution is a line below the map, not a button on it.
    await expect(page.locator(".maplibregl-ctrl-attrib")).toHaveCount(0);
    await expect(page.locator(".mapframe .attribution")).toContainText("OpenStreetMap");

    await page.getByRole("button", { name: "Gebiet zeichnen" }).click();
    const box = (await map.boundingBox())!;
    const draft = page.getByTestId("draft-points");
    // Where MapLibre's attribution button would sit: bottom right of the map.
    await map.tap({ position: { x: box.width - 12, y: box.height - 12 } });
    await expect(draft).toHaveText("1 Punkt");
    await map.tap({ position: { x: 20, y: box.height - 12 } });
    await map.tap({ position: { x: 20, y: 20 } });
    await expect(draft).toHaveText("3 Punkte");
    await map.tap({ position: { x: box.width - 70, y: 20 } });
    await expect(draft).toHaveText("4 Punkte");

    await page.getByRole("button", { name: "Letzten Punkt entfernen" }).click();
    await expect(draft).toHaveText("3 Punkte");
    await page.getByTestId("area-name").fill("Ecke");
    await page.getByRole("button", { name: "Gebiet speichern" }).click();
    await expect(page.getByTestId("area")).toHaveCount(1);
    await expect(page.getByTestId("editor-message")).toContainText("Gebiet «Ecke» gespeichert");
  });

  test("the tools can be hidden to give the map the whole height", async ({ page, request }) => {
    const layout = await layoutOf(request, "Verein fuer Werkzeuge", false);
    await login(page);
    await page.goto(`/#admin/gemeinde/1/aufteilung/${layout.id}`);
    const map = page.getByTestId("editor-map");
    await expect(map).toHaveAttribute("data-ready", "true");
    // The tool panel is visible without scrolling.
    await expect(page.getByRole("button", { name: "Gebiet zeichnen" })).toBeInViewport();
    const before = (await map.boundingBox())!.height;
    await page.getByRole("button", { name: "Werkzeuge ausblenden" }).click();
    await expect.poll(async () => (await map.boundingBox())!.height).toBeGreaterThan(before + 200);
    await page.getByRole("button", { name: "Werkzeuge einblenden" }).click();
    await expect(page.getByRole("button", { name: "Gebiet zeichnen" })).toBeInViewport();
  });
});

test("a polygon drawn with the mouse on a laptop still works next to the side panel", async ({ page, request }) => {
  const layout = await layoutOf(request, "Verein fuer den Laptop", false);
  await login(page);
  await page.goto(`/#admin/gemeinde/1/aufteilung/${layout.id}`);
  const map = page.getByTestId("editor-map");
  await expect(map).toHaveAttribute("data-ready", "true");
  await drawArea(page, map, "Mitte", 7.9998, 8.0006);
  await expect(page.getByTestId("area")).toHaveCount(1);
  await expect(page.getByTestId("area-pieces")).toHaveText("11 Stücke");
});
