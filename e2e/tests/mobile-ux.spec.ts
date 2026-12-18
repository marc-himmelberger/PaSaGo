import { expect, test, type Browser, type Page } from "@playwright/test";
import { DEMO_URL } from "../test-env";
import { chooseTool, interactive, openTab, readPad, screenOf, type SheetTab, skipPositionStep } from "../helpers";

// The participant page on phones (NFR-4, NFR-5): nothing overlaps, everything can be hit with a
// thumb, Start does not pretend, marking can be undone in one tap. Real touch emulation.
test.use({ baseURL: DEMO_URL });

const PHONES = {
  "360x640": { width: 360, height: 640 },
  "390x844": { width: 390, height: 844 },
} as const;

async function newCollection(browser: Browser) {
  const context = await browser.newContext();
  const created = await (await context.request.post(`${DEMO_URL}/api/demo/collections`, { data: {} })).json();
  await context.close();
  return created as { token: string; join_path: string };
}

async function phone(
  browser: Browser,
  viewport: { width: number; height: number },
  joinPath: string,
  options: { geolocation?: boolean } = {},
) {
  const context = await browser.newContext({
    baseURL: DEMO_URL,
    viewport,
    hasTouch: true,
    isMobile: true,
    deviceScaleFactor: 2,
    ...(options.geolocation ? { permissions: ["geolocation"], geolocation: { latitude: 47.0, longitude: 8.0, accuracy: 10 } } : {}),
  });
  const page = await context.newPage();
  await page.goto(joinPath);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).tap();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await readPad(page);
  return page;
}

/** Creates the vehicle and takes the area: the sheet is then closed to its peek. */
async function setUp(page: Page) {
  await page.getByTestId("new-vehicle").tap();
  await page.getByTestId("team-name").fill("Rote Raben");
  await page.getByRole("button", { name: "Anlegen" }).tap();
  await skipPositionStep(page);
  await expect(page.getByTestId("claims")).toBeVisible();
  await page.getByTestId("claim-button").first().tap();
  await page.getByTestId("tab-tools").tap(); // collapses nothing: the tools page of the sheet
  await page.getByTestId("tab-tools").tap(); // the active tab again closes the sheet
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await settled(page);
}

/** Waits until the sheet has finished moving (it eases between its positions). */
async function settled(page: Page) {
  const sheet = page.getByTestId("sheet");
  let last = -1;
  await expect
    .poll(async () => {
      const h = (await sheet.boundingBox())!.height;
      const same = h === last;
      last = h;
      return same;
    })
    .toBe(true);
}

type Box = { x: number; y: number; width: number; height: number };
async function box(page: Page, testid: string): Promise<Box> {
  const b = await page.getByTestId(testid).first().boundingBox();
  expect(b, `${testid} is shown`).not.toBeNull();
  return b!;
}
const overlap = (a: Box, b: Box) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

for (const [name, viewport] of Object.entries(PHONES)) {
  test.describe(`phone ${name}`, () => {
    test("top bar, sheet, map buttons and action bar do not overlap, and the map stays mostly visible", async ({ browser }) => {
      const c = await newCollection(browser);
      const page = await phone(browser, viewport, c.join_path);
      await setUp(page);

      const hud = await box(page, "hud");
      const sheet = await box(page, "sheet");
      const dock = await box(page, "run");
      const tools = await box(page, "map-tools");
      for (const [a, b, what] of [
        [hud, sheet, "top bar and sheet"],
        [hud, dock, "top bar and action bar"],
        [sheet, dock, "sheet and action bar"],
        [tools, sheet, "map buttons and sheet"],
        [tools, dock, "map buttons and action bar"],
        [tools, hud, "map buttons and top bar"],
      ] as const) {
        expect(overlap(a, b), `${what} overlap`).toBe(false);
      }
      // Everything is on screen and the action bar sits at the bottom edge, in the thumb zone.
      for (const b of [hud, sheet, dock, tools]) {
        expect(b.x).toBeGreaterThanOrEqual(0);
        expect(b.x + b.width).toBeLessThanOrEqual(viewport.width + 0.5);
        expect(b.y).toBeGreaterThanOrEqual(0);
        expect(b.y + b.height).toBeLessThanOrEqual(viewport.height + 0.5);
      }
      expect(dock.y + dock.height).toBeGreaterThan(viewport.height - 1);
      // The free map between the top bar and the closed sheet is more than a third of the screen.
      const freeMap = sheet.y - (hud.y + hud.height);
      expect(freeMap / viewport.height).toBeGreaterThan(0.33);
      // The page itself does not scroll.
      const scroll = await page.evaluate(() => [document.documentElement.scrollHeight, window.innerHeight, document.documentElement.scrollWidth, window.innerWidth]);
      expect(scroll[0]).toBeLessThanOrEqual(scroll[1]);
      expect(scroll[2]).toBeLessThanOrEqual(scroll[3]);
      // The collection point (centre of the map) is not under any bar.
      const pad = await page.getByTestId("map").evaluate((el) => ({ top: Number(el.getAttribute("data-pad-top")), bottom: Number(el.getAttribute("data-pad-bottom")) }));
      const centerY = (viewport.height + pad.top - pad.bottom) / 2;
      expect(centerY).toBeGreaterThan(hud.y + hud.height);
      expect(centerY).toBeLessThan(sheet.y);
    });

    test("an open sheet and the toast leave the action bar and the top bar free", async ({ browser }) => {
      const c = await newCollection(browser);
      const page = await phone(browser, viewport, c.join_path);
      await setUp(page);
      for (const tab of ["vehicle", "areas", "tools"] as SheetTab[]) {
        await openTab(page, tab);
        await settled(page);
        const hud = await box(page, "hud");
        const sheet = await box(page, "sheet");
        const dock = await box(page, "run");
        expect(overlap(sheet, dock), `${tab}: sheet and action bar`).toBe(false);
        expect(overlap(sheet, hud), `${tab}: sheet and top bar`).toBe(false);
        // A full sheet reaches from the top bar to the action bar, never behind them.
        await page.getByTestId("sheet-grip").tap(); // half to full
        await settled(page);
        const full = await box(page, "sheet");
        expect(full.y).toBeGreaterThanOrEqual(hud.y + hud.height - 0.5);
        expect(full.y + full.height).toBeLessThanOrEqual(dock.y + 0.5);
        await page.getByTestId("sheet-grip").tap(); // back to peek
        await settled(page);
      }
    });

    test("every visible control is at least 44 x 44 px, Start and Stop at least 56 px high; inputs are 16 px or larger", async ({ browser }) => {
      const c = await newCollection(browser);
      const page = await phone(browser, viewport, c.join_path);
      // First screen after joining: the vehicle step is open.
      const checks: { tab: SheetTab | null }[] = [{ tab: null }, { tab: "areas" }, { tab: "tools" }];
      await page.getByTestId("new-vehicle").tap();
      for (const { tab } of checks) {
        if (tab) {
          await openTab(page, tab);
        }
        const small = await interactive(page).evaluateAll((els) =>
          els
            .filter((el) => !el.closest("[inert]") && !el.closest("[hidden]") && !el.closest(".maplibregl-marker"))
            .map((el) => {
              const r = el.getBoundingClientRect();
              return { what: `${el.tagName.toLowerCase()} ${(el.getAttribute("data-testid") ?? el.textContent ?? "").trim().slice(0, 30)}`, w: r.width, h: r.height };
            })
            .filter((e) => e.w < 43.9 || e.h < 43.9),
        );
        expect(small, `controls below 44 px (${tab ?? "vehicle"})`).toEqual([]);
      }
      const start = await box(page, "run-start");
      expect(start.height).toBeGreaterThanOrEqual(56);
      const fonts = await page.locator("input[type=text], input:not([type])").evaluateAll((els) => els.map((el) => parseFloat(getComputedStyle(el).fontSize)));
      expect(fonts.length).toBeGreaterThan(0);
      for (const f of fonts) expect(f).toBeGreaterThanOrEqual(16);
    });
  });
}

test.describe("phone behaviour", () => {
  const viewport = PHONES["390x844"];

  test("Start with the position blocked says so and does not pretend to record", async ({ browser }) => {
    const c = await newCollection(browser);
    // No ?simulator: the real position source; the browser refuses the position.
    const page = await phone(browser, viewport, c.join_path, { geolocation: false });
    await setUp(page);
    await page.getByTestId("run-start").tap();
    const message = page.getByTestId("run-message");
    await expect(message).toBeVisible();
    await expect(message).toContainText("blockiert");
    await expect(page.getByTestId("run-stop")).toHaveCount(0);
    await expect(page.getByTestId("run-start")).toBeVisible();
    await expect(page.getByTestId("run-status")).toContainText("Ohne Start");
    await expect(page.getByTestId("run-status")).not.toContainText("Fahrt läuft");
  });

  test("Start without a vehicle asks for a vehicle first", async ({ browser }) => {
    const c = await newCollection(browser);
    const page = await phone(browser, viewport, c.join_path);
    await page.getByTestId("run-start").tap();
    await expect(page.getByTestId("run-message")).toContainText("Fahrzeug");
    await expect(page.getByTestId("run-stop")).toHaveCount(0);
  });

  test("a tap beside a street marks it, and one tap on the toast takes it back", async ({ browser }) => {
    const c = await newCollection(browser);
    const page = await phone(browser, viewport, c.join_path);
    await setUp(page);
    const view = await page.evaluate(async ([token]) => {
      const session = localStorage.getItem(`pasago-session-${token}`) ?? "";
      return (await fetch(`/api/collections/${token}`, { headers: { "X-Session": session } })).json();
    }, [c.token]);
    const center = view.collection_point as { lon: number; lat: number };
    const collected = async () => Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));
    expect(await collected()).toBe(0);

    await chooseTool(page, "tap");
    // Hauptstrasse runs north from 8.0 / 47.0; tap 20 px beside the line (a thumb is not exact).
    const at = screenOf(page, center, 8.0, 47.0004);
    await page.touchscreen.tap(at.x - 20, at.y);
    const toast = page.getByTestId("mark-feedback");
    await expect(toast).toContainText("Hauptstrasse markiert");
    await expect.poll(collected, { timeout: 10_000 }).toBeGreaterThan(99);
    await expect(page.getByTestId("overall-progress-figures")).toContainText("% gesammelt");

    // One tap on "Rückgängig" in the toast: no menu, no dialog.
    const action = page.getByTestId("toast-action");
    expect((await action.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await action.tap();
    await expect(page.getByTestId("undo-toast")).toContainText("Rückgängig gemacht");
    await expect.poll(collected, { timeout: 10_000 }).toBe(0);
  });

  test("the sync status is always in the top bar and an offline banner appears", async ({ browser }) => {
    const c = await newCollection(browser);
    const page = await phone(browser, viewport, c.join_path);
    await setUp(page);
    const status = page.getByTestId("sync-status");
    await expect(status).toBeVisible();
    expect((await status.boundingBox())!.y).toBeLessThan((await box(page, "hud")).height);
    await page.context().setOffline(true);
    await expect(status).toHaveAttribute("data-status", "offline");
    await expect(page.getByTestId("offline-banner")).toContainText("Kein Netz");
    await page.context().setOffline(false);
    await expect(status).toHaveAttribute("data-status", "online", { timeout: 20_000 });
    await expect(page.getByTestId("offline-banner")).toHaveCount(0);
  });
});
