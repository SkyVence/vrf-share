//! vrf-share server: receives anonymous bundles and serves public aggregate statistics.
//!
//! Configuration (environment):
//!   VRF_SHARE_DATA_DIR     where the SQLite file and bundles live (default ./data). Keep it out
//!                          of any git repository.
//!   VRF_SHARE_CLIENT_KEY   the key compiled into release clients (required)
//!   VRF_SHARE_BIND         listen address (default 127.0.0.1:8080; put a TLS proxy in front)
//!   VRF_SHARE_TRUST_PROXY  1 = take the client IP from X-Forwarded-For (only behind your proxy)
//!   VRF_SHARE_MAX_BUNDLE_MB  largest accepted bundle (default 64)
//!   VRF_SHARE_QUEUES       queues accepted, comma-separated (default `competitive`)
//!
//! `vrf-share-server healthcheck` exits 0 when the running server answers /v1/health.
//!
//! Endpoints: see DESIGN.md §2.4. `GET /v1/stats` and `GET /` are public.

mod db;
mod limit;
mod stats;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tower_http::cors::CorsLayer;

use db::Db;

pub struct App {
    db: Db,
    data_dir: PathBuf,
    client_key: String,
    trust_proxy: bool,
    max_bundle: usize,
    queues: Vec<String>,
    limits: limit::Limits,
    stats: stats::Cache,
}

type Shared = Arc<App>;

/// JSON error with a status code; the CLI shows `error` to the user.
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("internal error: {e:#}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
    }
}

fn err(code: StatusCode, msg: impl Into<String>) -> ApiError {
    ApiError(code, msg.into())
}

fn client_ip(app: &App, headers: &HeaderMap, peer: SocketAddr) -> String {
    if app.trust_proxy
        && let Some(ip) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(forwarded_ip)
    {
        return ip.to_string();
    }
    peer.ip().to_string()
}

/// The address our own proxy saw: the last `X-Forwarded-For` entry. Earlier entries come from the
/// client and can be forged (Traefik, which Coolify uses, appends to whatever the client sent).
fn forwarded_ip(xff: &str) -> Option<&str> {
    xff.rsplit(',').map(str::trim).find(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    #[test]
    fn forwarded_ip_takes_the_proxy_entry() {
        use super::forwarded_ip;
        assert_eq!(forwarded_ip("203.0.113.9"), Some("203.0.113.9"));
        assert_eq!(forwarded_ip("1.2.3.4, 203.0.113.9"), Some("203.0.113.9"));
        assert_eq!(forwarded_ip("1.2.3.4,203.0.113.9 , "), Some("203.0.113.9"));
        assert_eq!(forwarded_ip(" "), None);
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, ApiError> {
    Ok(tokio::task::spawn_blocking(f).await.map_err(|e| anyhow::anyhow!(e))??)
}

/// Resolve the bearer token to an install id.
async fn auth(app: &Shared, headers: &HeaderMap) -> Result<String, ApiError> {
    let token = bearer(headers).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "missing token"))?.to_string();
    let app2 = app.clone();
    blocking(move || app2.db.install_for_token(&token))
        .await?
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "unknown token: run `vrf-share forget` or reinstall"))
}

async fn register(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let ip = client_ip(&app, &headers, peer);
    if !app.limits.register.allow(&ip) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "too many registrations from this address"));
    }
    let key = headers.get("x-client-key").and_then(|v| v.to_str().ok()).unwrap_or("");
    if key != app.client_key {
        return Err(err(StatusCode::FORBIDDEN, "unknown client: uploads need the official release build"));
    }
    let app2 = app.clone();
    let (install_id, token) = blocking(move || app2.db.register()).await?;
    Ok((StatusCode::CREATED, Json(json!({ "install_id": install_id, "token": token }))))
}

#[derive(Deserialize)]
struct NewUpload {
    fingerprint: String,
    size: u64,
    format_version: u32,
}

async fn create_upload(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(req): Json<NewUpload>,
) -> Result<Response, ApiError> {
    let install = auth(&app, &headers).await?;
    if !app.limits.uploads.allow(&install) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "upload limit reached for today"));
    }
    if req.format_version != vrf_share_bundle::FORMAT_VERSION {
        return Err(err(StatusCode::UPGRADE_REQUIRED, "this client is out of date: update vrf-share"));
    }
    if req.fingerprint.len() != 64 || !req.fingerprint.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(err(StatusCode::BAD_REQUEST, "bad fingerprint"));
    }
    if req.size as usize > app.max_bundle {
        return Err(err(StatusCode::PAYLOAD_TOO_LARGE, "bundle too large"));
    }
    let app2 = app.clone();
    let fp = req.fingerprint.to_ascii_lowercase();
    match blocking(move || app2.db.create_upload(&install, &fp, req.size)).await? {
        db::Created::New(id) => Ok((StatusCode::CREATED, Json(json!({ "upload_id": id }))).into_response()),
        db::Created::Duplicate => Err(err(StatusCode::CONFLICT, "this replay was already shared")),
    }
}

async fn put_upload(
    State(app): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let install = auth(&app, &headers).await?;
    let app2 = app.clone();
    let id2 = id.clone();
    if !blocking(move || app2.db.pending_upload_owned(&id2, &install)).await? {
        return Err(err(StatusCode::NOT_FOUND, "no such pending upload"));
    }
    // Parse and check off the async threads: a bundle is a few MB of Parquet.
    let queues = app.queues.clone();
    let checked = tokio::task::spawn_blocking(move || -> Result<vrf_share_bundle::MatchSummary, String> {
        let b = vrf_share_bundle::from_tar(&body).map_err(|e| e.to_string())?;
        vrf_share_bundle::check(&b).map_err(|e| e.to_string())?;
        if !queues.contains(&b.manifest.queue) {
            return Err(format!("{} matches aren't collected (only {})", b.manifest.queue, queues.join(", ")));
        }
        Ok(vrf_share_bundle::summarize(&b))
    });
    let body_again = checked.await.map_err(|e| anyhow::anyhow!(e))?;
    let app2 = app.clone();
    match body_again {
        Err(reason) => {
            let id2 = id.clone();
            let r2 = reason.clone();
            blocking(move || app2.db.reject_upload(&id2, &r2)).await?;
            tracing::info!(upload = %id, "rejected: {reason}");
            Err(err(StatusCode::UNPROCESSABLE_ENTITY, reason))
        }
        Ok(summary) => Ok(accept(app2, id, summary).await?.into_response()),
    }
}

async fn accept(
    app: Shared,
    id: String,
    summary: vrf_share_bundle::MatchSummary,
) -> Result<impl IntoResponse, ApiError> {
    let app2 = app.clone();
    let id2 = id.clone();
    blocking(move || app2.db.accept_upload(&id2, &summary)).await?;
    app.stats.invalidate();
    tracing::info!(upload = %id, "accepted");
    Ok((StatusCode::OK, Json(json!({ "status": "accepted" }))))
}

async fn forget(State(app): State<Shared>, headers: HeaderMap) -> Result<impl IntoResponse, ApiError> {
    let install = auth(&app, &headers).await?;
    let app2 = app.clone();
    let ids = blocking(move || app2.db.forget(&install)).await?;
    for id in &ids {
        let _ = tokio::fs::remove_file(bundle_path(&app, id)).await;
    }
    app.stats.invalidate();
    Ok(Json(json!({ "deleted_uploads": ids.len() })))
}

fn bundle_path(app: &App, id: &str) -> PathBuf {
    app.data_dir.join("bundles").join(format!("{id}.tar"))
}

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "format_version": vrf_share_bundle::FORMAT_VERSION, "min_client": "0.1.0" }))
}

async fn public_stats(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !app.limits.public.allow(&client_ip(&app, &headers, peer)) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "slow down"));
    }
    let app2 = app.clone();
    let body = blocking(move || app2.stats.get(&app2.db)).await?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=60")], body)
        .into_response())
}

async fn stats_page() -> impl IntoResponse {
    Html(include_str!("stats.html"))
}

/// `vrf-share-server healthcheck`: GET /v1/health on the bind address and exit 0 on 200.
/// Used by the container's HEALTHCHECK (the image has no shell or curl).
fn healthcheck() -> ! {
    use std::io::{Read, Write};
    let bind = std::env::var("VRF_SHARE_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let port = bind.rsplit(':').next().unwrap_or("8080");
    let ok = (|| -> std::io::Result<bool> {
        let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
        s.write_all(b"GET /v1/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut head = [0u8; 12];
        s.read_exact(&mut head)?;
        Ok(head.starts_with(b"HTTP/1.1 200"))
    })()
    .unwrap_or(false);
    std::process::exit(if ok { 0 } else { 1 });
}

/// Ctrl-C or SIGTERM (what `docker stop` and systemd send).
async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
    tracing::info!("shutting down");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        healthcheck();
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let data_dir = PathBuf::from(std::env::var("VRF_SHARE_DATA_DIR").unwrap_or_else(|_| "data".into()));
    std::fs::create_dir_all(data_dir.join("bundles"))?;
    let client_key = std::env::var("VRF_SHARE_CLIENT_KEY")
        .map_err(|_| anyhow::anyhow!("VRF_SHARE_CLIENT_KEY must be set (the key compiled into release clients)"))?;
    let max_mb: usize = std::env::var("VRF_SHARE_MAX_BUNDLE_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(64);
    let app = Arc::new(App {
        db: Db::open(&data_dir.join("vrf-share.sqlite"))?,
        data_dir,
        client_key,
        trust_proxy: std::env::var("VRF_SHARE_TRUST_PROXY").is_ok_and(|v| v == "1"),
        max_bundle: max_mb * 1024 * 1024,
        queues: std::env::var("VRF_SHARE_QUEUES")
            .unwrap_or_else(|_| "competitive".into())
            .split(',')
            .map(|q| q.trim().to_string())
            .collect(),
        limits: limit::Limits::default(),
        stats: stats::Cache::default(),
    });

    let api = Router::new()
        .route("/v1/register", post(register))
        .route("/v1/uploads", post(create_upload))
        .route("/v1/uploads/{id}", put(put_upload_and_store))
        .route("/v1/me", axum::routing::delete(forget))
        .route("/v1/health", get(health))
        .layer(DefaultBodyLimit::max(app.max_bundle));
    let public = Router::new()
        .route("/v1/stats", get(public_stats))
        .route("/", get(stats_page))
        .layer(CorsLayer::permissive());
    let router = api.merge(public).with_state(app);

    let bind: SocketAddr = std::env::var("VRF_SHARE_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into()).parse()?;
    tracing::info!("listening on {bind}");
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// PUT handler: write the bundle to disk first (so an accepted row always has its file), then
/// check it; a rejected bundle's file is removed again.
#[axum::debug_handler]
async fn put_upload_and_store(
    State(app): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(err(StatusCode::NOT_FOUND, "no such upload"));
    }
    let path = bundle_path(&app, &id);
    let tmp = path.with_extension("part");
    tokio::fs::write(&tmp, &body).await.map_err(anyhow::Error::from)?;
    let res = put_upload(State(app.clone()), Path(id), headers, body).await;
    let ok = matches!(&res, Ok(r) if r.status().is_success());
    if ok {
        tokio::fs::rename(&tmp, &path).await.map_err(anyhow::Error::from)?;
    } else {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    res
}
