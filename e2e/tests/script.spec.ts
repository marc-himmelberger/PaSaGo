import { expect, test, type Browser, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { sharePosition, skipPositionStep } from "../helpers";

// PRD FR-42: a script plays through a collection with the simulator, without manual input.
// Demo flavour of the page and demo server (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

const AUTH = { Authorization: `Bearer ${ADMIN_PASSWORD}` };
const LON = 8.0;

type Vehicle = { team_name: string; position: { lon: number; lat: number } | null };
type Fix = { lon: number; lat: number };
type Script = {
  drive(steps: { keys?: string; ticks: number; jump?: [number, number] }[]): Promise<void>;
  press(key: string): Promise<void>;
  release(key: string): Promise<void>;
  tick(n?: number): Promise<void>;
  fixes(): Promise<Fix[]>;
};
declare global {
  interface Window {
    pasagoScript: Script;
  }
}

async function collection(request: import("@playwright/test").APIRequestContext, day: string) {
  const layout = await (
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Skript ${day}` } })
  ).json();
  await request.post(`/api/admin/layouts/${layout.id}/areas`, {
    headers: AUTH,
    data: { name: "Mitte", polygon: [[7.999, 46.999], [8.001, 46.999], [8.001, 47.01], [7.999, 47.01]] },
  });
  return (await request.post("/api/admin/collections", { headers: AUTH, data: { layout_id: layout.id, day } })).json();
}

/** A window that joins like a user: nickname, vehicle, area; sharing its position is up to the caller. */
async function joined(browser: Browser, joinPath: string, nickname: string, flags: string, team?: string): Promise<Page> {
  const page = await (await browser.newContext({ baseURL: DEMO_URL })).newPage();
  const [path, hash] = joinPath.split("#");
  await page.goto(`${path}${flags}#${hash}`);
  await page.getByTestId("nickname").fill(nickname);
  await page.getByRole("button", { name: "Beitreten" }).click();
  if (team) {
    await page.getByTestId("new-vehicle").click();
    await page.getByTestId("team-name").fill(team);
    await page.getByTestId("icon-owl").click();
    await page.getByRole("button", { name: "Anlegen" }).click();
    await expect(page.getByTestId("vehicle").filter({ hasText: team })).toHaveCount(1);
    await skipPositionStep(page);
    await page.getByTestId("claim-area").filter({ hasText: "Mitte" }).getByTestId("claim-button").click();
    await expect(page.getByTestId("claim-area").filter({ hasText: "Mitte" }).getByTestId("claimants")).toContainText(team);
  }
  return page;
}

async function positionsSeenBy(page: Page, token: string) {
  return page.evaluate(async (t) => {
    const session = localStorage.getItem(`pasago-session-${t}`) ?? "";
    const res = await fetch(`/api/collections/${t}/positions`, { headers: { "X-Session": session } });
    return (await res.json()).vehicles as Vehicle[];
  }, token);
}

test("a script joins, creates a vehicle, claims an area and drives; a second window sees it live", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-07-01");
  const token = c.join_path.split("#join/")[1];
  const anna = await joined(browser, c.join_path, "Anna", "?simulator=7&noise=0&manual=1&free=1", "Skript-Raben");
  const ben = await joined(browser, c.join_path, "Ben", "");

  await sharePosition(anna);
  // 60 ticks of 0.5 s north at 10 m/s: 300 m, no waiting for the clock.
  await anna.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 60 }]));
  await expect
    .poll(async () => (await positionsSeenBy(ben, token))[0]?.position?.lat ?? 0, { timeout: 30_000 })
    .toBeGreaterThan(47.0026);
  await expect(ben.locator(".vehicle-marker")).toContainText("Skript-Raben");
});

test("the same inputs give the same fixes by keyboard and by script", async ({ request, browser }) => {
  test.setTimeout(120_000);
  async function run(day: string, viaKeyboard: boolean) {
    const c = await collection(request, day);
    const page = await joined(browser, c.join_path, "Anna", "?simulator=3&noise=5&manual=1", "Vergleich");
    await sharePosition(page);
    await page.evaluate(() => window.pasagoScript.tick(0)); // waits until the simulator runs
    if (viaKeyboard) {
      await page.keyboard.down("w");
      await page.evaluate(() => window.pasagoScript.tick(10));
      await page.keyboard.up("w");
      await page.keyboard.down("d");
      await page.evaluate(() => window.pasagoScript.tick(10));
      await page.keyboard.up("d");
    } else {
      await page.evaluate(() =>
        window.pasagoScript.drive([{ keys: "w", ticks: 10 }, { keys: "d", ticks: 10 }]),
      );
    }
    return page.evaluate(() => window.pasagoScript.fixes());
  }
  const byKeyboard = await run("2027-07-02", true);
  const byScript = await run("2027-07-03", false);
  expect(byScript).toHaveLength(20);
  expect(byScript).toEqual(byKeyboard);
});

test("a single injected jump reaches the server and is not lost to the send throttle", async ({ request, browser }) => {
  test.setTimeout(120_000);
  const c = await collection(request, "2027-07-04");
  const token = c.join_path.split("#join/")[1];
  const anna = await joined(browser, c.join_path, "Anna", "?simulator=5&noise=0&manual=1", "Springer");
  const ben = await joined(browser, c.join_path, "Ben", "");
  await sharePosition(anna);
  await anna.evaluate(() => window.pasagoScript.drive([{ ticks: 1 }]));
  await expect.poll(async () => (await positionsSeenBy(ben, token))[0]?.position?.lon).toBeCloseTo(LON, 5);

  // One fix 5 km to the east, followed at once by a fix back on the street.
  const posted: number[] = [];
  anna.on("request", (r) => {
    if (r.method() === "POST" && r.url().endsWith("/positions")) posted.push(r.postDataJSON().lon);
  });
  await anna.evaluate(() => window.pasagoScript.drive([{ ticks: 1, jump: [5000, 0] }, { ticks: 1 }]));
  // Every fix is sent in order, also the jump (it used to be overwritten before the 4 s send timer).
  await expect.poll(() => posted.length, { timeout: 15_000 }).toBe(2);
  expect(posted[0]).toBeGreaterThan(LON + 0.05);
  expect(posted[1]).toBeCloseTo(LON, 5);
});
