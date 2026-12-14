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

/** Switches the position sharing on from the vehicle page of the sheet. */
export async function sharePosition(page: Page) {
  // The sheet may still be settling (the first state of the collection can move it); open the
  // vehicle page again until the button can be tapped.
  await expect(async () => {
    await openTab(page, "vehicle");
    await page.getByTestId("share-position").click({ timeout: 3_000 });
  }).toPass({ timeout: 30_000 });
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
