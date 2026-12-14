# Admin access

Notes for building on the Platform Admin access (PRD FR-6). Terms follow `GLOSSARY.md`.

- The Platform Admin password is a static secret from the operator's environment: `PASAGO_ADMIN_PASSWORD`. It is never stored in the repository. The server fails at start with a clear message if it is missing or empty. Tests use fictional values injected at runtime.
- `server::admin::router(config, store, source)` holds **all** setup functions, nested under `/api/admin`. Every route requires `Authorization: Bearer <password>`, otherwise `401`. Later setup functions (area layouts, export/import, ...) must be added to this router so they are protected the same way. Participant routes never share it.
- Routes: `GET /municipalities` (with street data versions and piece counts), `POST /municipalities` (`{osm_relation_id, name}`), `POST /municipalities/{id}/import` (creates a new street data version).
- `server::admin::AdminConfig` (`new`, `from_env`) is the configuration; `ConfigError::Missing` the failure.
- Web: `web/src/Admin.svelte`, shown at `/#admin` and below it (`web/src/main.ts`); the password is kept in `sessionStorage` for the tab (`web/src/admin/session.svelte.ts`). A `401` on any call (expired or changed password) leads back to the login with "Deine Sitzung ist abgelaufen"; "Abmelden" forgets the password.
- **Structure and routes (hash routes, `web/src/admin/route.svelte.ts`):** `#admin` Gemeinden; `#admin/gemeinde/<id>` one Gemeinde in three steps (Strassendaten, Gebietsaufteilungen, Sammlungen); `#admin/gemeinde/<id>/aufteilung/<id>` editor; `#admin/gemeinde/<id>/sammlung-neu` create a Sammlung; `#admin/sammlung/<id>` Collection Overview; `#admin/diagnose` GPS-Diagnose. A breadcrumb shows where you are.
- **Design system:** `web/src/admin/admin.css`, everything scoped under `.adm` so participant pages are untouched. Controls are at least 44 px (`--tap`), focus is always visible, German copy in informal "du" with glossary terms; destructive or far-reaching actions ask first with a dialog whose buttons carry the verb (`web/src/admin/ConfirmDialog.svelte`). The e2e `admin-ux.spec.ts` checks the 44 px rule at 820x1180.
- Further routes: `GET /today` (`{day}`, Swiss time by the server's clock: the default day of a new collection), `GET /collections/{id}/overview` and `GET /collections/{id}/pieces` (see `docs/collections.md`).
- E2E: `e2e/tests/admin.spec.ts`; `e2e/overpass-stub.mjs` fakes Overpass with the Musterhausen fixture; `e2e/test-env.ts` holds the fictional test password.
