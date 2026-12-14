import { DEMO_URL } from "../test-env";
import { expect, test } from "@playwright/test";

// The server with the fictional demo municipality (see playwright.config.ts).
test.use({ baseURL: DEMO_URL });

test("the demo municipality is shown on our own base map, with attribution and pieces per status", async ({
  page,
}) => {
  const requests: string[] = [];
  page.on("request", (r) => requests.push(r.url()));
  const tileRanges: (string | undefined)[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith(".pmtiles")) tileRanges.push(r.headers()["range"]);
  });

  await page.goto("/");

  await expect(page.getByTestId("map")).toHaveAttribute("data-ready", "true");
  await expect(page.getByTestId("municipality")).toHaveText("Musterhausen");

  // Pieces: 24 in the demo municipality, with a distinct look per status.
  await expect(page.getByTestId("map")).toHaveAttribute("data-pieces", "24");
  for (const status of ["open", "collected", "controlled", "excluded"]) {
    await expect(page.getByTestId(`legend-${status}`)).toBeVisible();
  }
  const colors = await page
    .locator("[data-testid^=legend-] .swatch")
    .evaluateAll((els) => els.map((e) => getComputedStyle(e).backgroundColor));
  expect(new Set(colors).size).toBe(4);

  // Base map: the tile file comes from this server, fetched in ranges; the base map layers are drawn.
  await expect(page.getByTestId("map")).toHaveAttribute("data-basemap", "true");
  expect(tileRanges.length).toBeGreaterThan(0);
  expect(tileRanges.every((r) => r?.startsWith("bytes="))).toBe(true);

  // Attribution (NFR-8).
  await expect(page.locator(".maplibregl-ctrl-attrib")).toContainText("OpenStreetMap");

  // No request to public OpenStreetMap tile servers.
  const origin = new URL(page.url()).origin;
  const foreign = requests.filter((u) => u.startsWith("http") && !u.startsWith(origin));
  expect(foreign).toEqual([]);
});
