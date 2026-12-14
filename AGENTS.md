# PaSaGo – Agent instructions

## ⚠️ The glossary is binding

[`GLOSSARY.md`](GLOSSARY.md) defines the vocabulary of this project and is **binding** for everything you write: code, tests, documentation, issues, commit messages and UI texts.

- Use the glossary's English terms in code and docs, and its German terms in the UI.
- Do **not** use the synonyms listed under `_Avoid_`.
- If a term you need is missing or seems wrong, raise it and update the glossary first. Do not invent a new term silently.
- If a document contradicts the glossary, the glossary wins.

## UI work

Before changing participant or admin UI read [`docs/ux-guidelines.md`](docs/ux-guidelines.md): the decided layout, the review method (mobile emulation, measured audits, re-audit rounds on real data) and the engineering lessons.

## Engineering rules

Architecture decisions are in `docs/adr/`, the milestone order in `docs/roadmap.md`, requirements in `docs/product/PRD.md`.

- **Domain logic lives only in the Rust `domain` crate** (pure, no I/O, runs natively and as WASM). The TypeScript shell contains no domain logic (ADR 0001).
- **Browser location APIs (Geolocation, Wake Lock) are used in exactly one place: the position source.** Everything else gets positions through the position source interface (real, keyboard simulator, script). This keeps a later native wrapper (Capacitor) a drop-in.
- **Demo mode and the simulator are not compiled into production builds** (PRD FR-43).
- Only fictional data in the repository; never real personal, location or access data.
- The CI must be green before a milestone counts as done: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace`, WASM build.

## Agent skills

### Issue tracker

Issues and specs live as GitHub Issues (`gh` CLI). See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
