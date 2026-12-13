// Stands in for the Overpass API in e2e tests: answers every request with the
// fictional Musterhausen fixture. Usage: node overpass-stub.mjs <port>
import { createServer } from "node:http";
import { readFileSync } from "node:fs";

const fixture = readFileSync(new URL("../crates/server/tests/fixtures/musterhausen_v1.json", import.meta.url));
const port = Number(process.argv[2]);

createServer((req, res) => {
  if (req.url === "/health") return res.end("ok");
  req.resume();
  req.on("end", () => {
    res.setHeader("Content-Type", "application/json");
    res.end(fixture);
  });
}).listen(port, "127.0.0.1");
