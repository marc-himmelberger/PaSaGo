import { mkdirSync } from "node:fs";
import { expect, test, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { openTab, readPad, screenOf } from "../helpers";

// Round 6 of the participant phone UI: the toast is never covered or covering, the guided first
// steps leave the map visible, a tap between two streets asks which one was meant, and the iOS
// details. Real touch emulation.
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const SHOTS = process.env.PASAGO_SHOTS; // a directory: also writes screenshots there

async function shot(page: Page, name: string) {
  if (!SHOTS) return;
  mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: `${SHOTS}/${name}.png` });
}

/** A collection in the fictional Musterhausen with two areas: Hauptstrasse (1001), Kurzgasse (1002), Mittelweg (1003). */
async function collection(request: APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Runde 6 ${day}` } })
  ).json();
  for (const [name, w, e] of [
    ["Nord", 7.999, 8.0006],
    ["Süd", 8.0006, 8.004],
  ] as const) {
    await request.post(`/api/admin/layouts/${layout.id}/areas`, {
      headers: AUTH,
      data: { name, polygon: [[w, 46.999], [e, 46.999], [e, 47.002], [w, 47.002]] },
    });
  }
  return (await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })
  ).json()) as { token: string; join_path: string };
}

async function join(browser: Browser, joinPath: string, viewport = { width: 390, height: 844 }) {
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  const page = await context.newPage();
  await page.goto(joinPath);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).tap();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await readPad(page);
  return page;
}

async function newVehicle(page: Page) {
  await page.getByTestId("new-vehicle").tap();
  await page.getByTestId("team-name").fill("Rote Raben");
  await page.getByRole("button", { name: "Anlegen" }).tap();
  await expect(page.getByTestId("tab-vehicle")).toContainText("Rote Raben");
  await page.getByTestId("position-skip").tap();
}

async function centerOf(request: APIRequestContext, page: Page, token: string) {
  const session = await page.evaluate((key) => localStorage.getItem(key), `pasago-session-${token}`);
  const view = await (await request.get(`/api/collections/${token}`, { headers: { "X-Session": session! } })).json();
  return view.collection_point as { lon: number; lat: number };
}

const collected = async (page: Page) => Number(await page.getByTestId("overall-progress").getAttribute("data-collected-m"));
const boxOf = async (page: Page, selector: string) => (await page.locator(selector).first().boundingBox())!;
const overlaps = (a: { x: number; y: number; width: number; height: number }, b: typeof a) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/** Switches to the Markieren tab with the several-streets option on and the sheet closed. */
async function multiWithClosedSheet(page: Page) {
  await openTab(page, "tools");
  await page.getByTestId("tool-tap").check();
  await page.getByTestId("multi-toggle").check();
  await page.getByTestId("tab-tools").tap();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await page.waitForTimeout(500);
}

for (const open of [false, true]) {
  test(`after a multi-select confirm the toast and its Rückgängig are reachable (sheet ${open ? "open" : "peeked"})`, async ({ request, browser }) => {
    test.setTimeout(120_000);
    const c = await collection(request, open ? "2027-09-02" : "2027-09-01");
    const page = await join(browser, c.join_path);
    const center = await centerOf(request, page, c.token);
    await multiWithClosedSheet(page);

    // With nothing selected there is no bar, only a hint at the top.
    await expect(page.getByTestId("selection")).toHaveCount(0);
    await expect(page.getByTestId("multi-hint")).toBeVisible();

    const haupt = screenOf(page, center, 8.0, 47.0008);
    const mittel = screenOf(page, center, 8.0007905, 47.00012);
    await page.touchscreen.tap(haupt.x, haupt.y);
    await page.touchscreen.tap(mittel.x, mittel.y);
    await expect(page.getByTestId("selection")).toHaveAttribute("data-count", "2");
    if (open) {
      await page.getByTestId("tab-tools").tap();
      await expect(page.getByTestId("sheet")).not.toHaveAttribute("data-snap", "peek");
      await page.waitForTimeout(500);
    }
    await page.getByTestId("selection-confirm").tap();
    await expect(page.getByTestId("mark-feedback")).toContainText("2 Strassen markiert");
    await expect.poll(() => collected(page), { timeout: 10_000 }).toBeGreaterThan(50);
    await expect(page.getByTestId("selection")).toHaveCount(0);
    await shot(page, `multi-confirmed-${open ? "open" : "peeked"}`);

    // The toast is not covered by anything: a real touch on its button undoes the marking.
    const toast = await page.getByTestId("toast").boundingBox();
    const button = (await page.getByTestId("toast-action").boundingBox())!;
    const hit = await page.evaluate(
      ([x, y]) => document.elementFromPoint(x, y)?.closest('[data-testid="toast-action"]') !== null,
      [button.x + button.width / 2, button.y + button.height / 2],
    );
    expect(hit, "the Rückgängig button is the topmost element at its centre").toBe(true);
    expect(toast).not.toBeNull();
    await page.getByTestId("toast-action").tap();
    await expect.poll(() => collected(page), { timeout: 10_000 }).toBe(0);
  });
}

test("toasts never cover the attribution button and 'Du fährst jetzt' goes away by itself", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-09-03");
  const page = await join(browser, c.join_path);
  await newVehicle(page);
  await openTab(page, "areas");
  await page.getByTestId("claim-area").filter({ hasText: "Nord" }).getByTestId("claim-button").tap();
  const toast = page.getByTestId("toast");
  await expect(toast).toContainText("Du fährst jetzt");
  await page.waitForTimeout(400); // the sheet eases down
  const started = Date.now();
  const attribution = ".maplibregl-ctrl-attrib";
  await expect(page.locator(attribution)).toBeVisible();
  expect(overlaps((await toast.boundingBox())!, await boxOf(page, attribution)), "claim toast over the (i) button").toBe(false);
  await shot(page, "toast-claimed");
  // Changing the tab does not move the toast onto the button either.
  await page.getByTestId("tab-tools").tap();
  if (await toast.count()) expect(overlaps((await toast.boundingBox())!, await boxOf(page, attribution))).toBe(false);
  await expect(toast).toHaveCount(0, { timeout: 6_000 });
  expect(Date.now() - started, "lifetime of the toast in ms").toBeLessThanOrEqual(5_500);

  // A marking toast (with Rückgängig) and the "no street" toast keep clear of it as well.
  await expect(page.getByTestId("tab-tools")).toHaveAttribute("aria-selected", "true");
  await page.getByTestId("tool-tap").check();
  await page.getByTestId("tab-tools").tap();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await page.waitForTimeout(500);
  const center = await centerOf(request, page, c.token);
  const haupt = screenOf(page, center, 8.0, 47.0008);
  await page.touchscreen.tap(haupt.x, haupt.y);
  await expect(toast).toContainText("markiert");
  expect(overlaps((await toast.boundingBox())!, await boxOf(page, attribution)), "marking toast over the (i) button").toBe(false);
  const far = screenOf(page, center, 7.9993, 47.0008);
  await page.touchscreen.tap(far.x, far.y);
  await expect(page.getByTestId("no-street")).toBeVisible();
  expect(overlaps((await toast.boundingBox())!, await boxOf(page, attribution)), "no-street toast over the (i) button").toBe(false);
});

test("a tap between two streets asks which one was meant; a clear tap marks at once", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-09-04");
  const page = await join(browser, c.join_path);
  const center = await centerOf(request, page, c.token);
  await openTab(page, "tools");
  await page.getByTestId("tool-tap").check();
  await page.getByTestId("tab-tools").tap();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  await page.waitForTimeout(500);

  // Hauptstrasse is at lon 8.0, Kurzgasse is 18 px east of it: halfway there both are equally near.
  const near = screenOf(page, center, 8.0003953, 47.00008);
  const kurz = (await page.evaluate(() => 0)) + near.x;
  await page.touchscreen.tap(kurz - 9.2, near.y);
  await expect(page.getByTestId("street-ask")).toBeVisible();
  await expect(page.getByTestId("street-ask")).toContainText("Meintest du");
  expect(await collected(page)).toBe(0);
  await shot(page, "ask");
  // The question stays while the page reloads the collection in the background (every 5 s), however slow the phone.
  await page.waitForResponse((r) => r.url().endsWith(`/api/collections/${c.token}`) && r.request().method() === "GET", { timeout: 10_000 });
  await page.waitForTimeout(300);
  await expect(page.getByTestId("street-ask")).toBeVisible();
  await page.getByTestId("ask-cancel").tap();
  await expect(page.getByTestId("street-ask")).toHaveCount(0);
  expect(await collected(page)).toBe(0);

  await page.waitForTimeout(400);
  await page.touchscreen.tap(kurz - 9.2, near.y);
  await expect(page.getByTestId("street-ask")).toBeVisible();
  await page.getByTestId("ask-second").tap();
  await expect(page.getByTestId("street-ask")).toHaveCount(0);
  await expect(page.getByTestId("mark-feedback")).toContainText("markiert");
  expect(await collected(page)).toBeGreaterThan(0);
});

for (const [width, height] of [
  [390, 844],
  [360, 640],
] as const) {
  test(`the guided steps keep 40 % of the map at ${width}x${height}`, async ({ request, browser }) => {
    test.setTimeout(120_000);
    const c = await collection(request, `2027-10-${width % 28}`);
    const page = await join(browser, c.join_path, { width, height });
    const share = async () => {
      await page.waitForTimeout(700); // the sheet eases
      const [hud, sheet, map] = await Promise.all(["hud", "sheet", "map"].map(async (id) => (await page.getByTestId(id).boundingBox())!));
      return (sheet.y - (hud.y + hud.height)) / map.height;
    };
    expect(await share(), "step 1").toBeGreaterThanOrEqual(0.4);
    await shot(page, `step1-${width}x${height}`);
    await newVehicle(page);
    await expect(page.getByTestId("next-step-claim")).toBeVisible();
    expect(await share(), "step 2").toBeGreaterThanOrEqual(0.4);
    await shot(page, `step2-${width}x${height}`);
    // The areas are still reachable by scrolling inside the sheet.
    const claim = page.getByTestId("claim-button").first();
    await claim.scrollIntoViewIfNeeded();
    await claim.tap();
    await expect(page.getByTestId("tab-areas")).toContainText(/Nord|Süd/);
  });
}

test("the map shows a loading state until it is ready", async ({ request, browser }) => {
  const c = await collection(request, "2027-09-05");
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  const page = await context.newPage();
  await page.route("**/pieces", async (route) => {
    await new Promise((r) => setTimeout(r, 1500));
    await route.continue();
  });
  await page.goto(c.join_path);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).tap();
  await expect(page.getByTestId("map-loading")).toContainText("Karte wird geladen");
  await shot(page, "map-loading");
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await expect(page.getByTestId("map-loading")).toHaveCount(0);
});

test("the Mehr box sits inside its area card", async ({ request, browser }) => {
  const c = await collection(request, "2027-09-06");
  const page = await join(browser, c.join_path);
  await newVehicle(page);
  await openTab(page, "areas");
  const area = page.getByTestId("area-progress").first();
  await area.getByTestId("area-more").tap();
  const card = (await area.boundingBox())!;
  const more = (await area.locator(".more").boundingBox())!;
  await shot(page, "mehr");
  expect(more.x).toBeGreaterThanOrEqual(card.x - 0.5);
  expect(more.x + more.width).toBeLessThanOrEqual(card.x + card.width + 0.5);
  const inner = (await area.locator(".more button").first().boundingBox())!;
  expect(inner.x + inner.width).toBeLessThanOrEqual(card.x + card.width + 0.5);
});

test("copy: the Start hint no longer contradicts tap marking, one tap hint everywhere", async ({ request, browser }) => {
  const c = await collection(request, "2027-09-07");
  const page = await join(browser, c.join_path);
  await expect(page.getByTestId("run-status")).toContainText("Ohne Start markiert die Fahrt nicht automatisch.");
  await expect(page.getByTestId("run-status")).not.toContainText("nichts markiert");
  await openTab(page, "tools");
  await page.getByTestId("tool-tap").check();
  await expect(page.getByTestId("marking")).toContainText("Tippe eine Strasse an, um den Abschnitt als gesammelt zu markieren");
});

test("iOS details: no selection or callout on the chrome, no tap flash, join page fits the screen", async ({ request, browser }) => {
  const c = await collection(request, "2027-09-08");
  const context = await browser.newContext({ baseURL: DEMO_URL, viewport: { width: 390, height: 664 }, hasTouch: true, isMobile: true });
  const page = await context.newPage();
  await page.goto(c.join_path);
  await expect(page.getByTestId("nickname")).toBeVisible();
  const fits = await page.evaluate(() => ({ doc: document.documentElement.scrollHeight, view: window.innerHeight }));
  expect(fits.doc, "join page height").toBeLessThanOrEqual(fits.view);
  const style = (selector: string, prop: string) =>
    page.evaluate(([s, p]) => getComputedStyle(document.querySelector(s)!).getPropertyValue(p), [selector, prop]);
  expect(await style("main.join", "user-select")).toBe("none");
  expect(await style('[data-testid="nickname"]', "user-select")).toBe("text");
  expect(await style("main.join", "-webkit-touch-callout")).toMatch(/none|^$/);
  expect(await style("html", "-webkit-tap-highlight-color")).toMatch(/rgba\(0, 0, 0, 0\)|transparent/);
  await page.getByTestId("nickname").fill("Anna");
  await page.getByRole("button", { name: "Beitreten" }).tap();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  expect(await style('[data-testid="map"]', "user-select")).toBe("none");
  expect(await style('[data-testid="tab-tools"]', "touch-action")).toBe("manipulation");
  // The sheet is inert while closed, and the grip and the tabs outside of it still work.
  expect(await page.getByTestId("sheet").locator(".content").evaluate((el) => (el as HTMLElement).inert)).toBe(false);
  await page.getByTestId("tab-tools").tap();
  await expect(page.getByTestId("sheet")).not.toHaveAttribute("data-snap", "peek");
  await page.getByTestId("tab-tools").tap();
  await expect(page.getByTestId("sheet")).toHaveAttribute("data-snap", "peek");
  expect(await page.getByTestId("sheet").locator(".content").evaluate((el) => (el as HTMLElement).inert)).toBe(true);
});

test("the sheet follows a touch drag and has a button alternative (click and keyboard)", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-09-09");
  const page = await join(browser, c.join_path);
  await newVehicle(page);
  await expect(page.getByTestId("next-step-claim")).toBeVisible();
  const client = await page.context().newCDPSession(page);
  const touch = (type: "touchStart" | "touchMove" | "touchEnd", x: number, y: number) =>
    client.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y }] });
  const drag = async (dy: number) => {
    await page.waitForTimeout(700); // the sheet has settled (a state change may have resized it)
    const grip = (await page.getByTestId("sheet-grip").boundingBox())!;
    const x = grip.x + grip.width / 2;
    const y = grip.y + grip.height / 2;
    await touch("touchStart", x, y);
    for (let i = 1; i <= 10; i++) await touch("touchMove", x, y + (dy * i) / 10);
    await touch("touchEnd", x, y + dy);
    await page.waitForTimeout(400);
  };
  const sheet = page.getByTestId("sheet");

  // Close it by touch (drag down), open it again by touch (drag up from the closed sheet).
  await expect(sheet).not.toHaveAttribute("data-snap", "peek");
  await drag(300);
  await expect(sheet).toHaveAttribute("data-snap", "peek");
  await drag(-300);
  await expect(sheet).not.toHaveAttribute("data-snap", "peek");

  // The button alternative: ArrowDown closes, a click cycles peek, half, full, peek; ArrowUp opens.
  const grip = page.getByTestId("sheet-grip");
  await grip.focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(sheet).toHaveAttribute("data-snap", "peek");
  await grip.click();
  await expect(sheet).toHaveAttribute("data-snap", "half");
  await grip.click();
  await expect(sheet).toHaveAttribute("data-snap", "full");
  await grip.click();
  await expect(sheet).toHaveAttribute("data-snap", "peek");
  await grip.focus();
  await page.keyboard.press("ArrowUp");
  await expect(sheet).toHaveAttribute("data-snap", "half");
  await page.keyboard.press("ArrowUp");
  await expect(sheet).toHaveAttribute("data-snap", "full");
});
