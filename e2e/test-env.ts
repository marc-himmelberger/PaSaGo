// Fictional test secret handed to the server at runtime (never a real password).
export const ADMIN_PASSWORD = "fictional-e2e-password";

// Ports of the servers the e2e run starts. Override them (PASAGO_E2E_PORT, PASAGO_E2E_DEMO_PORT,
// PASAGO_E2E_OVERPASS_PORT) when another run on the same machine already uses the defaults.
export const PORT = Number(process.env.PASAGO_E2E_PORT ?? 4173);
export const OVERPASS_PORT = Number(process.env.PASAGO_E2E_OVERPASS_PORT ?? 4174);
export const DEMO_PORT = Number(process.env.PASAGO_E2E_DEMO_PORT ?? 4175);
export const DEMO_URL = `http://127.0.0.1:${DEMO_PORT}`;
// A demo server with two municipalities (the demo start page with its map, village-start.spec.ts).
export const DEMO_MULTI_PORT = Number(process.env.PASAGO_E2E_DEMO_MULTI_PORT ?? DEMO_PORT + 10);
export const DEMO_MULTI_URL = `http://127.0.0.1:${DEMO_MULTI_PORT}`;
