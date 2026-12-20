# CI: layout, caches, timings

Targets (issue #30): build, lint and unit feedback in under 1 minute, the full run (including e2e) in under 5 minutes, honest Playwright timeouts.

## Jobs (`.github/workflows/ci.yml`)

| Job | What | Runs when |
|---|---|---|
| `changes` | path filters (`dorny/paths-filter`) | always |
| `rust` | fmt, clippy, unit tests, WASM build (fast feedback) | always |
| `build` | production and demo page, `svelte-check`, the e2e server (`cargo build -p server --features demo`); uploads them as one artefact | `web` filter |
| `e2e` | Playwright in 4 shards (`--shard=n/4`, 2 workers each) on the `build` artefact | after `build` |
| `e2e-report` | merges the 4 blob reports into one HTML and one JSON report; writes flaky and slowest tests to the job summary | after `e2e` |
| `image` | Docker build and the production-image smoke checks | `image` filter |
| `deny` | cargo-deny | `rust` filter |
| `ci-ok` | aggregate: green when every job that ran is green, skipped jobs are fine | always |

Path filters: `rust` = `Cargo.*`, `crates/**`, `rust-toolchain.toml`, `deny.toml`; `web` = those plus `web/**`, `e2e/**`, `tiles/**`, `package.json`, `pnpm-*.yaml`; `image` = `Dockerfile`, `.dockerignore`, `Cargo.*`, `crates/**`, `web/**`, `tiles/**`, toolchain and pnpm files. A change to `ci.yml`, a tag `v*` and the weekly schedule run everything. A docs-only change runs `rust` (about a minute) and `ci-ok` only.

**Branch protection:** require the single check `ci-ok` instead of the individual jobs (they are skipped when a filter does not match, and a skipped required check blocks the merge button on some setups). The old names `rust`, `web`, `image`, `deny` should be removed from the required list (`web` no longer exists: it is `build` plus `e2e`).

## Caches

- Cargo registry and `target/`: `Swatinem/rust-cache` in `rust` and `build`.
- `wasm-bindgen-cli` 0.2.130: `taiki-e/install-action` (prebuilt binary, no compile). The Dockerfile downloads the same prebuilt release instead of `cargo install` (compile of several minutes on every layer-cache miss); other architectures fall back to the compile.
- Playwright browsers: `actions/cache` on `~/.cache/ms-playwright`, keyed by the Playwright version; on a hit only `playwright install-deps` runs.
- pnpm store: `actions/setup-node` with `cache: pnpm`.
- Docker layers: buildx `type=gha,scope=image,mode=max`.
- The e2e server is compiled once in `build` and handed to the shards as a binary (`PASAGO_E2E_SERVER_BIN`, see `e2e/playwright.config.ts`); without that variable the config runs `cargo run` as before (local use).

## Playwright settings

`e2e/playwright.config.ts`: per-test `timeout` 45 s, `expect.timeout` 20 s (the map start waits for MapLibre's `load` event with software WebGL, the one load-dependent step), `globalTimeout` 15 min on CI, `maxFailures: 10` on CI (fail fast when broadly broken), `retries: 1` on CI only (a test that passes on retry is reported as flaky in the job summary, not hidden), `trace: 'on-first-retry'`, 2 workers on CI. Locally `PASAGO_E2E_JSON=<file>` additionally writes a JSON report (durations).

No `waitForTimeout` in the specs. Waiting is done on conditions (`sheetSettled`, `nextFrames` in `e2e/helpers.ts`). The remaining time-based waits are two named helpers with a documented reason: `clickGuard` (the map ignores taps for 400 ms after a drag) and `quiet` (a negative assertion: nothing must change). Do not add new ones.

## What to check in the first real run

1. `changes` outputs match the diff (a docs-only PR: `build`, `e2e`, `image`, `deny` skipped, `ci-ok` green).
2. `build` uploads `target/debug/server` and the shards start it (`PASAGO_E2E_SERVER_BIN`); an exec-permission error means the `chmod` step is missing the file.
3. Each shard's duration and the spread between the shards (the partition is by test, not by duration: if one shard is much slower, raise the shard count or split a slow spec).
4. Playwright cache hit on the second run; the `install-deps` path works with a restored cache.
5. `e2e-report` produced one HTML/JSON report and a plausible flaky/slowest list (the `jq` filters were only tested on local reports).
6. `image`: the prebuilt wasm-bindgen layer; second run mostly cache hits; compare with the 250 s of `e72dff8`.
7. Whether 2 workers per shard is right for the 2-vCPU runner (check for timeouts under load; `retries: 1` hides a lot, look at the flaky list).
8. The artefact `e2e-build` (web dist plus the server binary) size and the 1-day retention.

First real run (`main`, 2026-12-19, all green): points 1, 2, 3 (shards 165 to 262 s, shard 2 slowest), 5 (report produced) and 8 hold; `image` took 308 s cold. The 5-minute target was missed on the cold run (428 s wall time); points 4, 6 and 7 need a cached second run. Branch protection now requires `ci-ok` on `main` (admins may still push).

## Timings (fill in from the first real runs)

Before: from the runs in issue #30. After: first run and a cached run of this branch.

| Job | Before `d947a47` | Before `e72dff8` | After, cold | After, cached |
|---|---|---|---|---|
| fast feedback (`rust`) | 47 s | 70 s | 68 s | 109 s |
| `deny` | 39 s | 41 s | 45 s | 36 s |
| `image` | 33 s | 250 s | 308 s | 228 s |
| e2e (`web` before; `build` + slowest shard + `e2e-report` after) | 189 s | 473 s | 108 s + 262 s (slowest shard, no. 2; others 165 to 178 s) + 24 s = about 395 s | 73 s + 250 s (slowest shard, no. 2; others 131 to 182 s) + 22 s = about 345 s |
| wall time of the whole run | | | 428 s (run 50546159172, `main`, all green) | 417 s (run 50680654785, PR #33, all green; new Rust and web dependencies, so the caches were only partly warm) |

Local reference (WSL2, 16 cores, software WebGL, shared with other busy agents: load average 10 to 50, so these numbers are pessimistic and noisy):

- Full suite (102 tests): 8.8 min at `--workers=2` and 4.5 min at `--workers=4`, with the old 120 s per-test timeouts.
- Shards (`CI=true`, 2 workers, retries 1), run one after the other under load average 30 to 50: 29 / 26 / 22 / 25 tests (102 in total, so they partition the suite); 271 s, 207 s, 125 s, 70 s.
- Single tests take 2 to 22 s when the machine is not starved (the longest legitimate one is `control-mode`, 22 s; `positions` waits 30 s of real time for "outdated" and has its own 90 s timeout). Every failure seen locally (map start `data-ready` not reached in time, a tap stuck in "waiting for stable") passed when re-run alone in 2 to 6 s: CPU starvation, not product races. On a quiet 2-vCPU runner check whether they appear; `retries: 1` and the flaky list will show it.
- The per-test `setTimeout(90_000 to 180_000)` calls were removed from the specs (default 45 s now), except `positions.spec.ts` (90 s).
- Not changed: the app exposes no new readiness attributes; `sheetSettled` measures the sheet height instead.
