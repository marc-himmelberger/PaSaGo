import { expect, type Locator, type Page } from "@playwright/test";

const ZOOM = 15; // the zoom the collection map opens with

type Pad = { top: number; bottom: number; left: number };
const pads = new WeakMap<Page, Pad>();

/**
 * Reads how far the map is padded (the bars and the sheet cover part of it, so the map centre is
 * not the middle of the window). Call once the map is ready, before `screenOf`.
 */
export async function readPad(page: Page) {
  const map = page.getByTestId("map");
  const n = async (name: string) => Number((await map.getAttribute(name)) ?? 0);
  pads.set(page, { top: await n("data-pad-top"), bottom: await n("data-pad-bottom"), left: await n("data-pad-left") });
}

/** Screen position (Web Mercator, 512 px tiles) of a point, relative to the map centre (after `readPad`). */
export function screenOf(page: Page, center: { lon: number; lat: number }, lon: number, lat: number) {
  const size = 512 * 2 ** ZOOM;
  const x = (l: number) => ((l + 180) / 360) * size;
  const y = (b: number) => {
    const s = Math.sin((b * Math.PI) / 180);
    return (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * size;
  };
  const viewport = page.viewportSize()!;
  const pad = pads.get(page) ?? { top: 0, bottom: 0, left: 0 };
  return {
    x: (viewport.width + pad.left) / 2 + x(lon) - x(center.lon),
    y: (viewport.height + pad.top - pad.bottom) / 2 + y(lat) - y(center.lat),
  };
}

export type SheetTab = "vehicle" | "areas" | "tools";

/** Shows a page of the bottom sheet (opens the sheet if it is closed). */
export async function openTab(page: Page, tab: SheetTab) {
  const button = page.getByTestId(`tab-${tab}`);
  const snap = await page.getByTestId("sheet").getAttribute("data-snap");
  if ((await button.getAttribute("aria-selected")) === "true" && snap !== "peek") return;
  await button.click();
  await expect(page.getByTestId("sheet")).not.toHaveAttribute("data-snap", "peek");
  await expect(button).toHaveAttribute("aria-selected", "true");
}

/** Opens an entry of the overflow menu ("history", "ranking", "about"). */
export async function openMenu(page: Page, id: "history" | "ranking" | "about") {
  await page.getByTestId("overflow-menu-button").click();
  await page.getByTestId(`menu-${id}`).click();
  await expect(page.getByTestId(`sheet-${id}`)).toBeVisible();
}

/** The nickname's session token, as the page keeps it. */
export function sessionOf(page: Page, token: string): Promise<string | null> {
  return page.evaluate((key) => localStorage.getItem(key), `pasago-session-${token}`);
}

/** Every element a person can tap that is visible: for the size checks. */
export function interactive(page: Page): Locator {
  return page.locator("button, a[href], input, [role=button], summary, select, textarea").filter({ visible: true });
}

/**
 * Switches the position sharing on: with "Ja, GPS nutzen" while the guided position step is open,
 * else with "Position teilen" on the vehicle page of the sheet.
 */
export async function sharePosition(page: Page) {
  // The sheet may still be settling (the first state of the collection can move it); open the
  // vehicle page again until the button can be tapped.
  await expect(async () => {
    await openTab(page, "vehicle");
    const step = page.getByTestId("position-yes");
    if (await step.isVisible()) await step.click({ timeout: 3_000 });
    else await page.getByTestId("share-position").click({ timeout: 3_000 });
  }).toPass({ timeout: 30_000 });
}

/** Answers the guided position step with "Überspringen (nur von Hand)" (the area step follows). */
export async function skipPositionStep(page: Page) {
  await expect(page.getByTestId("next-step-position")).toBeVisible();
  await page.getByTestId("position-skip").click();
  await expect(page.getByTestId("next-step-position")).toHaveCount(0);
}

/** Switches the position sharing off again. */
export async function stopSharing(page: Page) {
  await openTab(page, "vehicle");
  await page.getByTestId("stop-sharing").click();
}

/** Closes the page of the overflow menu. */
export async function closeMenu(page: Page) {
  await page.getByTestId("sheet-close").click();
  await expect(page.getByTestId("sheet-close")).toHaveCount(0);
}

/**
 * Shows the first history entry on the map (the history page is open): the page closes, the entry's
 * streets are named and outlined, the view is fitted to them, and one tap closes the focus again and returns to the history page (flash on the entry, same scroll).
 * `text` is what the card says (string: exact, RegExp: match).
 */
export async function showOnMap(page: Page, text: string | RegExp) {
  await page.getByTestId("history-open").first().click();
  // The history page is hidden, not closed: it keeps its list and scroll position.
  await expect(page.getByTestId("sheet-history")).toBeHidden();
  const card = page.getByTestId("history-focus");
  await expect(card).toBeVisible();
  await expect(page.getByTestId("history-focus-text")).toHaveText(text);
  await expect(card).not.toContainText("Stück");
  await expect(card).toHaveAttribute("data-in-view", "true");
  await expect.poll(async () => Number(await card.getAttribute("data-drawn"))).toBeGreaterThan(0);
  // The card sits below the top bar and leaves at least 40 % of the window for the map.
  const box = (await card.boundingBox())!;
  const hud = (await page.getByTestId("hud").boundingBox())!;
  expect(box.y).toBeGreaterThanOrEqual(hud.y + hud.height - 1);
  expect(box.y + box.height).toBeLessThan(page.viewportSize()!.height * 0.6);
  const scrollBefore = await page.getByTestId("sheet-history").locator("xpath=..").evaluate((el) => el.scrollTop).catch(() => 0);
  await page.getByTestId("history-focus-close").click();
  await expect(card).toHaveCount(0);
  // Back on the history page, the shown entry flashes briefly and the list did not move.
  await expect(page.getByTestId("sheet-history")).toBeVisible();
  await expect(page.getByTestId("history-entry").first()).toHaveAttribute("data-flash", "true");
  await expect(page.getByTestId("history-entry").first()).toHaveAttribute("data-flash", "false", { timeout: 5000 });
  const scrollAfter = await page.getByTestId("sheet-history").locator("xpath=..").evaluate((el) => el.scrollTop).catch(() => 0);
  expect(scrollAfter).toBe(scrollBefore);
  // Callers go on from the map: close the history page too.
  await closeMenu(page);
}

/**
 * Chooses how the map marks (Markieren tab, "Aus" is the default): "tap" (Antippen) or "drag" (Ziehen).
 * The sheet goes back to the state it had (a sheet that was at peek stays out of the map's way).
 */
export async function chooseTool(page: Page, tool: "off" | "tap" | "drag") {
  const sheet = page.getByTestId("sheet");
  const wasPeek = (await sheet.getAttribute("data-snap")) === "peek";
  await openTab(page, "tools");
  await page.getByTestId(`tool-${tool}`).check();
  await expect(page.getByTestId(`tool-${tool}`)).toBeChecked();
  if (wasPeek) {
    // The active tab again closes the sheet to peek.
    await page.getByTestId("tab-tools").click();
    await expect(sheet).toHaveAttribute("data-snap", "peek");
    await sheetSettled(page); // the sheet eases down
    await readPad(page);
  }
}

/**
 * Waits until the bottom sheet has stopped moving (its height is the same for several frames in a row):
 * it eases between peek, half and full, and a tap or a measurement during the move is a race.
 */
export async function sheetSettled(page: Page) {
  await page.getByTestId("sheet").evaluate(
    (el) =>
      new Promise<void>((resolve) => {
        let last = -1;
        let same = 0;
        const step = () => {
          const h = el.getBoundingClientRect().height;
          same = h === last ? same + 1 : 0;
          last = h;
          if (same >= 6) resolve();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
  );
}

/** Waits for the page to render the last change (two animation frames). */
export async function nextFrames(page: Page, frames = 2) {
  await page.evaluate(
    (n) =>
      new Promise<void>((resolve) => {
        const step = (left: number) => (left === 0 ? resolve() : requestAnimationFrame(() => step(left - 1)));
        step(n);
      }),
    frames,
  );
}

/**
 * The documented remaining sleeps of the suite (no `waitForTimeout` in the specs). Each is a time the page
 * itself defines, with no event to wait for. Do not add new ones: wait for a condition instead.
 */
async function sleepInPage(page: Page, ms: number) {
  await page.evaluate((t) => new Promise<void>((resolve) => setTimeout(resolve, t)), ms);
}

/** The map ignores a tap for 400 ms after a drag ends (`ignoreClicksUntil` in Marking.svelte): no event signals the end. */
export const clickGuard = (page: Page) => sleepInPage(page, 450);

/**
 * A negative assertion ("nothing changes"): give a wrong change time to show up before asserting its absence.
 * There is no event for something that must not happen; keep `ms` as short as the slowest polling it must outlast.
 */
export const quiet = (page: Page, ms: number) => sleepInPage(page, ms);
