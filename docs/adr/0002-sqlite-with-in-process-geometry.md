---
status: accepted
---

# SQLite is the database, and geometry is computed in the process

The server must run on a very small VM in Switzerland (and optionally on a homelab Kubernetes cluster), the load is small (up to 60 participants and 8 vehicles per collection, about 10 collections in parallel) and all streets of a municipality fit into memory. We use a single SQLite file with in-process geometry (`geo`, `rstar`) instead of PostgreSQL/PostGIS. A narrow data access layer keeps a later move to PostgreSQL possible. Backups are a deployment concern.
