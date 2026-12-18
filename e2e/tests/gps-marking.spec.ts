import { expect, test, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { sharePosition, stopSharing, skipPositionStep } from "../helpers";

// PRD FR-21, FR-23: Start/Stop and live marking by a simulated vehicle, played through the
// script interface (demo flavour of the page, see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };

type Script = { drive(steps: { keys?: string; ticks: number; jump?: [number, number] }[]): Promise<void> };
declare global {
  interface Window {
    pasagoScript: Script;
  }
}

/**
 * Nord (west) and Sued (east). Hauptstrasse (way 1001, 100 m, ten pieces) is in Nord; Mittelweg
 * (1003) runs parallel 60 m east, in Sued. Kurzgasse piece 0 is a border piece: the west half
 * (left, seen northwards) belongs to Nord, the east half to Sued.
 */
async function collection(request: APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Fahrt ${day}` } })
  ).json();
  const ids: Record<string, number> = {};
  for (const [name, west, east] of [
    ["Nord", 7.9998, 8.0006],
    ["Sued", 8.0006, 8.004],
  ] as const) {
    const area = await (
      await request.post(`/api/admin/layouts/${layout.id}/areas`, {
        headers: AUTH,
        data: { name, polygon: [[west, 46.999], [east, 46.999], [east, 47.002], [west, 47.002]] },
      })
    ).json();
    ids[name] = area.id;
  }
  await request.put(`/api/admin/layouts/${layout.id}/pieces/1002/0/halves`, {
    headers: AUTH,
    data: { left: ids.Nord, right: ids.Sued },
  });
  const created = await (
    await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })
  ).json();
  return { joinPath: created.join_path as string, token: created.token as string };
}

/** A window that joins like a user and creates a vehicle; `claim` is the area it claims, if any. */
async function joined(browser: Browser, joinPath: string, nickname: string, flags: string, team?: string, claim?: string) {
  const page = await (await browser.newContext({ baseURL: DEMO_URL })).newPage();
  const [path, hash] = joinPath.split("#");
  await page.goto(`${path}${flags}#${hash}`);
  await page.getByTestId("nickname").fill(nickname);
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  if (team) {
    await page.getByTestId("new-vehicle").click();
    await page.getByTestId("team-name").fill(team);
    await page.getByTestId("icon-owl").click();
    await page.getByRole("button", { name: "Anlegen" }).click();
    await expect(page.getByTestId("vehicle").filter({ hasText: team })).toHaveCount(1);
    await skipPositionStep(page);
  }
  if (claim) {
    const area = page.getByTestId("claim-area").filter({ hasText: claim });
    await area.getByTestId("claim-button").click();
    await expect(area.getByTestId("claimants")).toContainText(team!);
  }
  return page;
}

type Piece = { way: number; index: number; status: string; status_right: string };

/** Statuses of the pieces of one way, as the server serves them to a participant. */
async function pieces(page: Page, token: string, way: number): Promise<Piece[]> {
  return page.evaluate(
    async ([t, w]) => {
      const session = localStorage.getItem(`pasago-session-${t}`) ?? "";
      const res = await fetch(`/api/collections/${t}/pieces`, { headers: { "X-Session": session } });
      const all: { properties: Piece }[] = (await res.json()).features;
      return all.map((f) => f.properties).filter((p) => p.way === w).sort((a, b) => a.index - b.index);
    },
    [token, way] as const,
  );
}

const collected = async (page: Page, token: string, way: number) =>
  (await pieces(page, token, way)).filter((p) => p.status === "collected").map((p) => p.index);

test("driving marks pieces only between Start and Stop; jumps and parallel streets mark nothing", async ({ request, browser }) => {
  test.setTimeout(180_000);
  const c = await collection(request, "2027-08-01");
  // The vehicle claims Sued, yet Hauptstrasse (Nord) is marked: a claim never limits marking.
  const anna = await joined(browser, c.joinPath, "Anna", "?simulator=7&noise=3&manual=1&free=1", "Raben", "Sued");
  const ben = await joined(browser, c.joinPath, "Ben", "");

  await sharePosition(anna);
  await expect(anna.getByTestId("run-start")).toBeVisible();
  // Large button (FR-21): easy to hit while driving.
  const box = (await anna.getByTestId("run-start").boundingBox())!;
  expect(box.height).toBeGreaterThanOrEqual(60);

  // 10 ticks of 0.5 s at 10 m/s: 50 m north along Hauptstrasse, without Start.
  await anna.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 10 }]));
  await anna.waitForTimeout(1500);
  expect(await collected(ben, c.token, 1001)).toEqual([]);

  // Start: the next 40 m mark the pieces driven by at least half, live for Ben.
  await anna.getByTestId("run-start").click();
  await expect(anna.getByTestId("run-status")).toContainText("Fahrt läuft");
  await anna.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 8 }]));
  await expect.poll(async () => (await collected(ben, c.token, 1001)).length, { timeout: 15_000 }).toBeGreaterThanOrEqual(3);
  await expect(ben.getByTestId("overall-progress")).toHaveAttribute("data-collected-m", /^(?!0(\.0+)?$)/, { timeout: 15_000 });
  const afterDrive = await collected(ben, c.token, 1001);
  expect(afterDrive).toEqual(expect.arrayContaining([6, 7]));
  for (const index of [0, 1, 2, 3, 9]) expect(afterDrive).not.toContain(index);

  // One impossible jump 5 km away (noise on): nothing more is marked.
  await anna.evaluate(() => window.pasagoScript.drive([{ ticks: 1, jump: [5000, 0] }, { ticks: 1 }]));
  await anna.waitForTimeout(1500);
  expect(await collected(ben, c.token, 1001)).toEqual(afterDrive);

  // Stop; the vehicle keeps sharing its position and keeps driving to the end of the street.
  await anna.getByTestId("run-stop").click();
  await expect(anna.getByTestId("run-status")).toContainText("Ohne Start");
  await anna.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 6 }]));
  await expect
    .poll(
      async () =>
        ben.evaluate(async (t) => {
          const session = localStorage.getItem(`pasago-session-${t}`) ?? "";
          const res = await fetch(`/api/collections/${t}/positions`, { headers: { "X-Session": session } });
          return (await res.json()).vehicles[0]?.position?.lat ?? 0;
        }, c.token),
      { timeout: 15_000 },
    )
    .toBeGreaterThan(47.001);
  await anna.waitForTimeout(1500);
  expect(await collected(ben, c.token, 1001)).toEqual(afterDrive);

  // The parallel street 60 m away and the side street stay open.
  for (const way of [1002, 1003]) {
    expect((await pieces(ben, c.token, way)).every((p) => p.status === "open" && p.status_right === "open")).toBe(true);
  }
});

// FR-23: on a border street the half of the claimed area is marked, both halves without claim
// or with a claim of a third area.
for (const [claim, left, right] of [
  ["Nord", "collected", "open"],
  ["Sued", "open", "collected"],
  [undefined, "collected", "collected"],
] as const) {
  test(`a border piece is marked ${claim ? `by the half of ${claim}` : "on both halves without a claim"}`, async ({
    request,
    browser,
  }) => {
    test.setTimeout(120_000);
    const c = await collection(request, `2027-08-1${claim === "Nord" ? 1 : claim === "Sued" ? 2 : 3}`);
    // Starts at the south end of Kurzgasse (18 m, one border piece) and drives north.
    const flags = "?simulator=3&noise=0&manual=1&start=8.0003953,47.0";
    const page = await joined(browser, c.joinPath, "Carla", flags, "Frosch", claim);
    await sharePosition(page);
    await page.getByTestId("run-start").click();
    await expect(page.getByTestId("run-stop")).toBeVisible();
    await page.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 5 }]));
    await expect
      .poll(async () => (await pieces(page, c.token, 1002))[0]?.status_right, { timeout: 15_000 })
      .toBe(right);
    const [piece] = await pieces(page, c.token, 1002);
    expect(piece.status).toBe(left);
    expect(piece.status_right).toBe(right);
  });
}

// The screen stays awake while collecting: the wake lock is requested by the position source,
// when Start asks for sharing, and released when sharing stops (Stop alone keeps sharing).
test("the wake lock is held while the position is shared and released afterwards", async ({ request, browser }) => {
  test.setTimeout(90_000);
  const c = await collection(request, "2027-08-20");
  const context = await browser.newContext({
    baseURL: DEMO_URL,
    permissions: ["geolocation"],
    geolocation: { latitude: 47.0, longitude: 8.0, accuracy: 10 },
  });
  await context.addInitScript(() => {
    const counts = { requested: 0, released: 0 };
    (window as unknown as { wakeLockCounts: typeof counts }).wakeLockCounts = counts;
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: {
        request: async () => {
          counts.requested += 1;
          return { release: async () => void (counts.released += 1) };
        },
      },
    });
  });
  const page = await context.newPage();
  const [path, hash] = c.joinPath.split("#");
  await page.goto(`${path}#${hash}`);
  await page.getByTestId("nickname").fill("Dora");
  await page.getByRole("button", { name: "Beitreten" }).click();
  await page.getByTestId("new-vehicle").click();
  await page.getByTestId("team-name").fill("Wach");
  await page.getByTestId("icon-owl").click();
  await page.getByRole("button", { name: "Anlegen" }).click();
  await expect(page.getByTestId("vehicle").filter({ hasText: "Wach" })).toHaveCount(1);

  const counts = () => page.evaluate(() => (window as unknown as { wakeLockCounts: { requested: number; released: number } }).wakeLockCounts);
  expect((await counts()).requested).toBe(0);
  await page.getByTestId("run-start").click();
  await expect.poll(async () => (await counts()).requested).toBe(1);
  await page.getByTestId("run-stop").click();
  await page.waitForTimeout(500);
  expect((await counts()).released).toBe(0);
  await stopSharing(page);
  await expect.poll(async () => (await counts()).released).toBe(1);
});
