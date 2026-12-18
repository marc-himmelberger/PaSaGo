import { expect, test, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { ADMIN_PASSWORD, DEMO_URL } from "../test-env";
import { sharePosition, skipPositionStep } from "../helpers";

// PRD FR-22, FR-27, FR-28: control mode, played through the script interface by simulated
// vehicles (demo flavour of the page, see playwright.config.ts).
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
    await request.post("/api/admin/municipalities/1/layouts", { headers: AUTH, data: { name: `Kontrolle ${day}` } })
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
async function joined(browser: Browser, joinPath: string, nickname: string, flags: string, team?: string, claim?: string, icon = "owl") {
  const page = await (await browser.newContext({ baseURL: DEMO_URL })).newPage();
  const [path, hash] = joinPath.split("#");
  await page.goto(`${path}${flags}#${hash}`);
  await page.getByTestId("nickname").fill(nickname);
  await page.getByRole("button", { name: "Beitreten" }).click();
  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  if (team) {
    await page.getByTestId("new-vehicle").click();
    await page.getByTestId("team-name").fill(team);
    await page.getByTestId(`icon-${icon}`).click();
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


const statuses = async (page: Page, token: string, way: number) => (await pieces(page, token, way)).map((p) => p.status);

test("a control run turns Collected pieces into Controlled and leaves Open ones, any time", async ({ request, browser }) => {
  test.setTimeout(180_000);
  const c = await collection(request, "2027-09-01");
  const flags = "?simulator=7&noise=0&manual=1";
  const anna = await joined(browser, c.joinPath, "Anna", flags, "Raben", "Nord", "owl");
  const ben = await joined(browser, c.joinPath, "Ben", flags, "Frosch", "Nord", "frog");
  for (const page of [anna, ben]) await sharePosition(page);

  // Anna drives 50 m, then collects the next 40 m of Hauptstrasse; the rest stays open.
  await expect(anna.getByTestId("run-mode-collect")).toHaveAttribute("aria-pressed", "true");
  await anna.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 10 }]));
  await anna.getByTestId("run-start").click();
  await expect(anna.getByTestId("run-status")).toContainText("Sammeln: Fahrt läuft");
  await anna.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 8 }]));
  await expect.poll(async () => (await collected(ben, c.token, 1001)).length, { timeout: 15_000 }).toBeGreaterThanOrEqual(3);
  await anna.getByTestId("run-stop").click();
  const before = await statuses(ben, c.token, 1001);
  const collectedBefore = before.flatMap((s, i) => (s === "collected" ? [i] : []));
  expect(collectedBefore.length).toBeLessThan(10);

  // Ben starts a control run while the rest of the area is still open (FR-27) and drives
  // the whole street: Collected becomes Controlled, Open stays Open.
  await ben.getByTestId("run-mode-control").click();
  await expect(ben.getByTestId("run-mode-control")).toHaveAttribute("aria-pressed", "true");
  await ben.getByTestId("run-start").click();
  await expect(ben.getByTestId("run-status")).toContainText("Kontrollieren: Fahrt läuft");
  // The mode cannot change during a run.
  await expect(ben.getByTestId("run-mode-collect")).toBeDisabled();
  await ben.evaluate(() => window.pasagoScript.drive([{ keys: "w", ticks: 20 }]));
  await expect
    .poll(async () => (await statuses(anna, c.token, 1001)).filter((s) => s === "controlled").length, { timeout: 20_000 })
    .toBe(collectedBefore.length);
  const after = await statuses(anna, c.token, 1001);
  after.forEach((s, i) => expect(s).toBe(collectedBefore.includes(i) ? "controlled" : "open"));
  await ben.getByTestId("run-stop").click();

  // Ben's own vehicle never collected here: no notice.
  await expect(ben.getByTestId("own-area-notice")).toHaveCount(0);
  // Anna collected in Nord and claims it: the notice appears in control mode, but does not forbid.
  await expect(anna.getByTestId("own-area-notice")).toHaveCount(0);
  await anna.getByTestId("run-mode-control").click();
  await expect(anna.getByTestId("own-area-notice")).toContainText("Nord");
  await anna.getByTestId("run-start").click();
  await expect(anna.getByTestId("run-status")).toContainText("Kontrollieren: Fahrt läuft");
  await anna.getByTestId("run-stop").click();
  await anna.getByTestId("run-mode-collect").click();
  await expect(anna.getByTestId("own-area-notice")).toHaveCount(0);

  // The notice comes from the operation log, not from this device (FR-28): it survives a reload ...
  await anna.reload();
  await expect(anna.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await anna.getByTestId("run-mode-control").click();
  await expect(anna.getByTestId("own-area-notice")).toContainText("Nord");
  // ... and a second device of the same vehicle (Cleo joins "Raben") shows it too, while Ben's
  // vehicle, which claims the same area but never collected there, still has none.
  const cleo = await (await browser.newContext({ baseURL: DEMO_URL })).newPage();
  const [path, hash] = c.joinPath.split("#");
  await cleo.goto(`${path}${flags}#${hash}`);
  await cleo.getByTestId("nickname").fill("Cleo");
  await cleo.getByRole("button", { name: "Beitreten" }).click();
  await expect(cleo.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await cleo.getByTestId("vehicle").filter({ hasText: "Raben" }).getByTestId("join-vehicle").click();
  await expect(cleo.getByTestId("vehicle").filter({ hasText: "Raben" })).toContainText("Cleo");
  await cleo.getByTestId("run-mode-control").click();
  await expect(cleo.getByTestId("own-area-notice")).toContainText("Nord");
  await ben.getByTestId("run-mode-control").click();
  await expect(ben.getByTestId("own-area-notice")).toHaveCount(0);
});
