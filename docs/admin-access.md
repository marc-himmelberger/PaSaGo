# Admin access

Notes for building on the Platform Admin access (PRD FR-6). Terms follow `GLOSSARY.md`.

- The Platform Admin password is a static secret from the operator's environment: `PASAGO_ADMIN_PASSWORD`. It is never stored in the repository. The server fails at start with a clear message if it is missing or empty. Tests use fictional values injected at runtime.
- `server::admin::router(config, store, source)` holds **all** setup functions, nested under `/api/admin`. Every route requires `Authorization: Bearer <password>`, otherwise `401`. Later setup functions (area layouts, export/import, ...) must be added to this router so they are protected the same way. Participant routes never share it.
- Routes: `GET /municipalities` (with street data versions and piece counts), `POST /municipalities` (`{osm_relation_id, name}`), `POST /municipalities/{id}/import` (creates a new street data version).
- `server::admin::AdminConfig` (`new`, `from_env`) is the configuration; `ConfigError::Missing` the failure.
- Web: `web/src/Admin.svelte`, shown at `/#admin`; the password is kept in `sessionStorage` for the tab.
- E2E: `e2e/tests/admin.spec.ts`; `e2e/overpass-stub.mjs` fakes Overpass with the Musterhausen fixture; `e2e/test-env.ts` holds the fictional test password.
