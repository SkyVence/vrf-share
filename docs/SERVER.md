# Running the server

The server is one binary with an SQLite file and a folder of bundles. It ships as a small
container image (static binary on distroless, about 23 MB, runs as a non-root user), deployed
with Docker Compose behind Caddy, which handles HTTPS.

```
git clone https://github.com/SkyVence/vrf-share && cd vrf-share
cp deploy/.env.example deploy/.env      # set VRF_SHARE_DOMAIN and VRF_SHARE_CLIENT_KEY
docker compose -f deploy/compose.yaml up -d --build
```

Or use the published image instead of building: set `image: ghcr.io/skyvence/vrf-share-server:latest`
in `deploy/compose.yaml` and drop the `build:` block (`docker login ghcr.io` first while the
repository is private). Release tags push `:<version>` and `:latest`.

- Data is in the `vrf-share_data` volume (`/data` in the container): back it up, e.g.
  `docker run --rm -v vrf-share_data:/d -v "$PWD":/b alpine tar czf /b/vrf-share-data.tgz -C /d .`
- Logs: `docker compose -f deploy/compose.yaml logs -f server`. Update: `git pull` and the same
  `up -d --build` (or `pull` + `up -d` with the published image).
- Only Caddy is published (ports 80/443); the API container is on an internal network, has a
  read-only filesystem, no capabilities, and a health check (`vrf-share-server healthcheck`).
- Without Docker: `cargo build --release -p vrf-share-server` and run the binary with the
  variables below behind any TLS proxy.

## Coolify

Coolify runs its own proxy (Traefik) with HTTPS, so use `deploy/coolify.yaml` (no Caddy, no
published ports) instead of `deploy/compose.yaml`:

1. New resource → your Git repository (a private repo needs Coolify's GitHub App or a deploy
   key) → build pack **Docker Compose**, branch `main`, Docker Compose Location
   `/deploy/coolify.yaml`.
2. Domain of the `server` service: `https://vrf-share.example.com:8080`. The `:8080` is the
   container port Coolify routes to; the public URL stays on 443. Point the DNS record at the
   Coolify server first so Let's Encrypt works.
3. Environment: set `VRF_SHARE_CLIENT_KEY` (`openssl rand -hex 24`). It must equal the
   `VRF_SHARE_CLIENT_KEY` repository secret, and `VRF_SHARE_ENDPOINT` must be
   `https://vrf-share.example.com` (no port, no trailing slash).
4. Deploy. The container is healthy once `/v1/health` answers; check
   `https://vrf-share.example.com/v1/health` from outside.

Leave Coolify's own health check off: it runs `curl`/`wget` in the container, which the
distroless image doesn't have. The image's `HEALTHCHECK` covers it. Data is in the
`vrf-share-data` volume (Coolify prefixes it with the resource id; see Persistent Storage);
back it up with Coolify's volume backups or the `docker run … tar` line above. Don't replace it
with a bind mount: the server runs as uid 65532 and a new host directory is owned by root.

If Cloudflare proxies the domain (orange cloud), the last `X-Forwarded-For` entry is a
Cloudflare address and rate limits become shared per Cloudflare edge; use DNS-only, or keep
it in mind. Uploads are up to 64 MB in one request, so keep any proxy timeout or body limit
above that (Cloudflare's free plan allows 100 MB).

| Variable | Default | |
|---|---|---|
| `VRF_SHARE_DATA_DIR` | `./data` | SQLite + `bundles/<id>.tar`. Back it up; never put it in a git repo. |
| `VRF_SHARE_CLIENT_KEY` | (required) | Must match the release secret. Rotating it locks out older releases. |
| `VRF_SHARE_BIND` | `127.0.0.1:8080` | |
| `VRF_SHARE_TRUST_PROXY` | off | `1` = rate-limit by the last `X-Forwarded-For` entry (only behind your own proxy). |
| `VRF_SHARE_MAX_BUNDLE_MB` | `64` | A 40-minute match is about 15 MB. |
| `VRF_SHARE_QUEUES` | `competitive` | Queues accepted (`competitive`, `unrated`, `other`), comma-separated. |

In the container `VRF_SHARE_DATA_DIR=/data` and `VRF_SHARE_BIND=0.0.0.0:8080` are preset, and
the compose file sets `VRF_SHARE_TRUST_PROXY=1`. Generate a client key with `openssl rand -hex 24`.

## Endpoints

| | | |
|---|---|---|
| `GET /` | public | stats page |
| `GET /v1/stats` | public, CORS | aggregate JSON: matches, rounds, kills, agent pick/win rates, maps, weapons, round results, rank tiers |
| `GET /v1/health` | public | format version, minimum client |
| `POST /v1/register` | `X-Client-Key` | `{install_id, token}` (10/hour per IP) |
| `POST /v1/uploads` | bearer | `{fingerprint, size, format_version}` → 201 `{upload_id}` / 409 already shared |
| `PUT /v1/uploads/{id}` | bearer | the bundle tar → 200 accepted / 422 rejected (reason in `error`) |
| `DELETE /v1/me` | bearer | deletes the install and all its uploads |

Every bundle is parsed and checked (`vrf_share_bundle::check`) before it is accepted; the
public numbers are computed from accepted bundles only, never from what a client claims.

## What the server keeps

Per install: a random id and the SHA-256 of its token. Per upload: the replay file fingerprint,
size, state and the bundle. Uploads from one install can be grouped (that's how `forget` works),
but nothing links an install to a person, and player ids inside bundles change every time. IP
addresses live only in the in-memory rate limiter.

## Training data

Bundles are plain tars of Parquet files: `tar xf <id>.tar` and read them with pandas, polars or
DuckDB. Each table's `p` is the row index in `players.parquet`.
