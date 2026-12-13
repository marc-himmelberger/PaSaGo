# PaSaGo – Agent instructions

## ⚠️ The glossary is binding

[`GLOSSARY.md`](GLOSSARY.md) defines the vocabulary of this project and is **binding** for everything you write: code, tests, documentation, issues, commit messages and UI texts.

- Use the glossary's English terms in code and docs, and its German terms in the UI.
- Do **not** use the synonyms listed under `_Avoid_`.
- If a term you need is missing or seems wrong, raise it and update the glossary first. Do not invent a new term silently.
- If a document contradicts the glossary, the glossary wins.

## Agent skills

### Issue tracker

Issues and specs live as GitHub Issues (`gh` CLI). See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
