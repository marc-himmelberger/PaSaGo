// Stands in for the Overpass API in e2e tests: answers with the fictional Musterhausen fixture.
// The first request for a municipality gets version 1 of the streets, every further request
// for the same municipality gets the changed version 2 (a re-import, PRD FR-1a).
// Usage: node overpass-stub.mjs <port>
import { createServer } from "node:http";
import { readFileSync } from "node:fs";

const fixture = (name) => readFileSync(new URL(`../crates/server/tests/fixtures/${name}`, import.meta.url));
const v1 = fixture("musterhausen_v1.json");
const junction = fixture("musterhausen_demo_junction.json");
const crossroads = fixture("musterhausen_crossroads.json");
const v2 = fixture("musterhausen_v2.json");
const port = Number(process.argv[2]);
const requests = new Map();

createServer((req, res) => {
  if (req.url === "/health") return res.end("ok");
  let body = "";
  req.on("data", (chunk) => (body += chunk));
  req.on("end", () => {
    const area = /area\(id(?::|%3A)(\d+)/i.exec(body)?.[1] ?? "";
    // A fictional municipality with a T junction in the middle of a piece (demo driving tests).
    if (area.endsWith("626262")) return res.end(junction);
    // Kreuzdorf: two border streets, each split into two ways digitised in opposite directions.
    if (area.endsWith("737373")) return res.end(crossroads);
    const count = (requests.get(area) ?? 0) + 1;
    requests.set(area, count);
    res.setHeader("Content-Type", "application/json");
    res.end(count === 1 ? v1 : v2);
  });
}).listen(port, "127.0.0.1");
