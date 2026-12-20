# PaSaGo

**PaSaGo – Die digitale Karte deiner Papiersammlung.**

PaSaGo makes paper collections (Papiersammlungen) in Swiss municipalities simpler, better coordinated and easier to oversee. All collecting teams share one map: they see which streets are done, where the other vehicles are, and which areas still need collecting or controlling. Traditional collection without the app stays part of the system.

> **Status:** Early stage. The product requirements are written; only a browser shell with an empty map exists so far.

## Features (MVP)

- Shared live map with streets divided into small pieces
- Areas that vehicles claim themselves
- Automatic GPS marking between Start and Stop, plus manual ticking for vehicles without GPS and traditionally collected areas
- Control drives as a separate mode, with a "controlled" status
- Overall and per-area progress bars
- History and undo of your own changes
- Short offline tolerance
- No accounts and no installation: join with a link and a nickname
- Demo mode with keyboard-steered simulated vehicles (local and tests only)

## Documentation

- [Product Requirements (PRD)](docs/product/PRD.md)
- [Glossary](GLOSSARY.md)
- [Architecture decisions](docs/adr/)

## Getting started

Requires [rustup](https://rustup.rs); the pinned toolchain (`rust-toolchain.toml`) is installed automatically on first use.

```sh
cargo test --workspace                                      # tests
PASAGO_ADMIN_PASSWORD=<secret> cargo run -p server         # server on 127.0.0.1:3000, GET /health
cargo build -p client-wasm --target wasm32-unknown-unknown  # WASM bridge
```

The server refuses to start without `PASAGO_ADMIN_PASSWORD`, the static password of the Platform Admin (set it in your environment, never in the repository). The admin page is at `/#admin`; its API is `/api/admin/*` and needs `Authorization: Bearer <password>`. Optional: `PASAGO_DB` (SQLite file, default `pasago.sqlite`), `PASAGO_OVERPASS_URL`. See [docs/admin-access.md](docs/admin-access.md).

### Web part and end-to-end tests

Requires Node 24 with [Corepack](https://nodejs.org/api/corepack.html) (provides pnpm) and the `wasm-bindgen` CLI in the version pinned in `Cargo.lock`:

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked
corepack enable          # once; use --install-directory <dir> if /usr/bin is not writable
pnpm install
pnpm build:web           # builds the WASM bridge and the Svelte page (production flavour) into web/dist
pnpm --filter web build:demo   # demo flavour with the keyboard simulator into web/dist-demo (local and tests only)
cargo run -p server      # serves web/dist (PASAGO_WEB_DIR) on http://127.0.0.1:3000
PASAGO_DEMO=1 PASAGO_WEB_DIR=web/dist-demo cargo run -p server --features demo   # demo mode: Musterhausen, simulator; open /#demo
pnpm dev:web             # alternative: Vite dev server with hot reload (needs the server for /health)
```

The base map comes from our own PMTiles file; see [docs/base-map.md](docs/base-map.md).

### Local demo with the real map of three municipalities

```sh
scripts/demo-local.sh        # first run: downloads, prepares, then serves http://127.0.0.1:3000/#demo
scripts/demo-local.sh up     # same, but the server keeps running in the background
scripts/demo-local.sh stop   # stops the background server
```

Needs Docker, curl and the toolchain above. The first run downloads the Geofabrik extract of Switzerland (about 530 MB, once) and cuts the municipalities Niederrohrdorf, Remetschwil and Oberrohrdorf from it (`PASAGO_DEMO_MUNICIPALITY`, comma separated; a single name starts the demo straight in that municipality). One base map covers all of them. Everything lands in the git-ignored folder `local/`, so the repository stays free of real location data. Later runs reuse it. `/#demo` then shows a map of the municipalities: tap one, choose or edit its area layouts (the layout editor is embedded) and press "Demo starten". "Simulation anschauen" (or `/#demo/show`) instead opens Show Mode: one simulated vehicle more than there are areas collects, stops at the buildings of the base map (30 s at a building of median size, in proportion to its area), unloads, helps and, once two areas are collected, controls by itself, in a loop (60× time by default; `?speed=`, `?seed=`, `?manual=1` with `window.pasagoShow.step(seconds)` for tests). **A demo server is for local use only:** to make the embedded editor work without a password it offers the admin routes unprotected under `/api/demo/admin` (demo builds in demo mode only, never in production). Details and the ODbL notes: [docs/base-map.md](docs/base-map.md).

Collections, join links and nicknames: see [docs/collections.md](docs/collections.md).

End-to-end tests (Playwright, in `e2e/`) start the server themselves on port 4173 and need a built page:

```sh
pnpm --filter e2e exec playwright install chromium   # once
pnpm build:web
pnpm --filter web build:demo
pnpm test:e2e
```

The tests never reuse a server they did not start. If another run on the same machine already holds the ports, set `PASAGO_E2E_PORT`, `PASAGO_E2E_OVERPASS_PORT` and `PASAGO_E2E_DEMO_PORT` (defaults 4173, 4174, 4175) to free ones; the run then fails loudly instead of testing against a foreign server.

On Ubuntu 20.04 (e.g. WSL2) Playwright does not offer a Chromium build; prefix both Playwright commands with `PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=ubuntu22.04-x64`.

## Deployment

A multi-stage `Dockerfile` builds the production image (no demo mode, no secrets; the admin password comes from `PASAGO_ADMIN_PASSWORD` at run time). Run commands, a compose example, backup and restore of the SQLite file, and notes for a small VM in Switzerland: [docs/deployment.md](docs/deployment.md). Platform Admins also find a GPS diagnostics page at `/#admin` (after login).

## Contributing

Issues and ideas are welcome via [GitHub Issues](https://github.com/marc-himmelberger/PaSaGo/issues). Please do not add real personal, location or access data to this repository; use the fictional demo municipality for examples and tests.

## License

[MIT](LICENSE)
