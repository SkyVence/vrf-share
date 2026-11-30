# Running the server

The server is one binary with an SQLite file and a folder of bundles. Put a TLS proxy in front.

```
VRF_SHARE_DATA_DIR=/var/lib/vrf-share \
VRF_SHARE_CLIENT_KEY=<same value as the GitHub secret> \
VRF_SHARE_BIND=127.0.0.1:8080 \
VRF_SHARE_TRUST_PROXY=1 \
vrf-share-server
```

| Variable | Default | |
|---|---|---|
| `VRF_SHARE_DATA_DIR` | `./data` | SQLite + `bundles/<id>.tar`. Back it up; never put it in a git repo. |
| `VRF_SHARE_CLIENT_KEY` | (required) | Must match the release secret. Rotating it locks out older releases. |
| `VRF_SHARE_BIND` | `127.0.0.1:8080` | |
| `VRF_SHARE_TRUST_PROXY` | off | `1` = rate-limit by `X-Forwarded-For` (only behind your own proxy). |
| `VRF_SHARE_MAX_BUNDLE_MB` | `64` | A 40-minute match is about 15 MB. |
| `VRF_SHARE_QUEUES` | `competitive` | Queues accepted (`competitive`, `unrated`, `other`), comma-separated. |

`deploy/` has a systemd unit and a Caddy site. Generate a client key with
`openssl rand -hex 24`.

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
