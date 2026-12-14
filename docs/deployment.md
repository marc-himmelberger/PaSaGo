# Deployment

How to run PaSaGo in production on a small VM (PRD FR-43, FR-44, NFR-8, NFR-9; ADR 0002, 0004). Terms follow `GLOSSARY.md`.

## What the image contains

The `Dockerfile` builds a multi-stage image:

- the server (`cargo build --release -p server`, **without** the `demo` feature) and the production flavour of the web page (`pnpm build:web`, `web/dist`);
- no demo mode and no simulator (FR-43): the demo routes are not compiled in, and the page bundle does not contain the simulator or the demo start page, whatever environment variables are set;
- no secrets. The Platform Admin password is read from `PASAGO_ADMIN_PASSWORD` at start; the server refuses to start without it. The image sets only non-secret defaults: `PASAGO_ADDRESS=0.0.0.0:3000`, `PASAGO_DB=/data/pasago.sqlite`, `PASAGO_WEB_DIR=/app/web`, `PASAGO_TILES_DIR=/app/tiles`;
- a fictional placeholder tile file (`musterhausen.pmtiles`) in `/app/tiles`. The web page learns the file name from the server (`GET /api/config`: the first `*.pmtiles` file by name in `PASAGO_TILES_DIR`), so the name does not matter. Mount your own tiles over that directory, and keep only one `.pmtiles` file in it (see [base-map.md](base-map.md)).

The container runs as a non-root user (uid 10001). The database lives on the volume `/data`.

## Run

```sh
docker build -t pasago .
docker volume create pasago-data
docker run -d --name pasago --restart unless-stopped \
  -e PASAGO_ADMIN_PASSWORD="$PASAGO_ADMIN_PASSWORD" \
  -v pasago-data:/data \
  -v "$PWD/tiles:/app/tiles:ro" \
  -p 127.0.0.1:3000:3000 \
  pasago
curl http://127.0.0.1:3000/health
```

Or with Docker Compose: copy `compose.example.yaml` to `compose.yaml`, put `PASAGO_ADMIN_PASSWORD=<secret>` into an untracked `.env` next to it (or export it), then `docker compose up -d --build`.

Choose a long random password (for example `openssl rand -base64 24`) and keep it in the operator's password manager, not in the repository, the image or the compose file. Changing it means restarting the container with a new value.

Optional: `PASAGO_OVERPASS_URL` (street data import source, default the public Overpass API).

## Small VM in Switzerland

Participants' positions and collection data are personal-adjacent, so host in Switzerland.

1. Rent a small VM at a Swiss provider (1 vCPU, 1 GB RAM, 10 GB disk is plenty for the MVP; the server is one process with an embedded SQLite file). Pick a region in Switzerland.
2. Install Docker Engine and the Compose plugin. Allow only ports 22, 80 and 443 in the firewall; port 3000 stays on the loopback interface.
3. Run PaSaGo as above, published on `127.0.0.1:3000` only.
4. Put a TLS reverse proxy in front on 443. The browser location APIs and the wake lock only work on HTTPS, so TLS is required, not optional. Example with Caddy (automatic Let's Encrypt certificate):

   ```
   pasago.example.ch {
       reverse_proxy 127.0.0.1:3000
   }
   ```

5. Point the DNS name at the VM, then open `https://pasago.example.ch/#admin`.
6. Generate the tiles for your municipality (see [base-map.md](base-map.md)) and copy the `.pmtiles` file into the mounted `tiles/` directory on the VM (any file name; if the directory holds several `.pmtiles` files, the first by name is used, so remove the placeholder).
7. Enable automatic security updates of the VM, and schedule the backup below.

## Backup and restore of the SQLite database

All state is the single file `/data/pasago.sqlite` (the journal mode is the SQLite default, so a stopped server leaves one consistent file). Back it up regularly to a place outside the VM, e.g. an encrypted copy at a second Swiss location. The file contains collections, nicknames and tracks: treat backups as sensitive and never put them into the repository.

Backup (a short stop guarantees a consistent file):

```sh
docker stop pasago
docker run --rm -v pasago-data:/data:ro -v "$PWD:/backup" debian:bookworm-slim \
  cp /data/pasago.sqlite "/backup/pasago-$(date +%F).sqlite"
docker start pasago
```

Without downtime, if `sqlite3` is installed on the VM, use the online backup, which copies a consistent snapshot while the server runs:

```sh
sqlite3 "$(docker volume inspect pasago-data -f '{{ .Mountpoint }}')/pasago.sqlite" ".backup 'pasago-$(date +%F).sqlite'"
```

Restore (replaces the current database):

```sh
docker stop pasago
docker run --rm -v pasago-data:/data -v "$PWD:/backup:ro" debian:bookworm-slim \
  sh -c 'cp /backup/pasago-2027-01-31.sqlite /data/pasago.sqlite && chown 10001 /data/pasago.sqlite'
docker start pasago
```

After a restore, check `https://<host>/health` and log into `/#admin`. Test the restore on a spare machine before you rely on it.

## Upgrade

```sh
git pull && docker build -t pasago . && docker stop pasago && docker rm pasago
# then the `docker run` command from above again; the volume keeps the database
```

Take a backup first.

## GPS diagnostics page (FR-44)

Open `https://<host>/#admin` on the phone, log in with the admin password and press "GPS-Diagnose öffnen". The page starts the device location through the position source and shows position, accuracy, time and mean interval of updates, whether the screen is kept awake (wake lock) and the interruptions with their time (page went to the background or the screen locked, wake lock released by the browser). It sends nothing to the server and is not part of any participant link (`/#join/<token>`). Typical use: lock the phone, wait, unlock, and read when and how often updates stopped.
