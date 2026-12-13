---
status: accepted
---

# Domain logic is written once in Rust and runs on the server and, as WASM, in the browser

The rules for pieces, progress, GPS plausibility, snapping and undo must run in the browser (offline queue, instant display, undo preview) and on the server (authoritative state). Two implementations would drift apart, so one pure Rust `domain` crate (no I/O) is compiled natively for the server and to WASM for the browser. The browser UI is a thin TypeScript/Svelte shell with MapLibre that contains no domain logic.

**Considered options:** TypeScript everywhere (one language, but a weaker fit for the resource-constrained server and less appealing for the core logic); Go server plus TypeScript client (duplicated logic). A reduced Rust ecosystem for map matching is accepted: snapping and shortest paths are built on `rstar` and `petgraph`.
