//! Serveur OPDS 1.2, Web Companion et API REST embarquée avec authentification par jeton.

mod koreader_sync;
mod web_api;
mod xml_feed;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, HOST, ORIGIN, SET_COOKIE};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Router};
use base64::Engine;
use md5::{Digest, Md5};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::book_service::BookService;
use crate::sync_service::SyncService;
use vellum_domain::VellumResult;

pub use web_api::{
    BookDto, ChapterContentDto, ContentSearchQuery, ExportQuery, FormatDto, ProgressUpdateDto,
    TocItemDto,
};
pub use xml_feed::{escape_xml, get_mime_type, CatalogQuery};

/// Loopback by default: exposing the server on the LAN is an explicit opt-in.
pub const DEFAULT_BIND_HOST: &str = "127.0.0.1";
/// Bind address used when LAN sharing is enabled.
pub const LAN_BIND_HOST: &str = "0.0.0.0";

const SESSION_COOKIE: &str = "vellum_token";

/// Generates a random access token for the server (122 bits of entropy).
pub fn generate_access_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// How clients reach the server: port, access token and whether it is exposed on the LAN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpdsAccess {
    pub port: u16,
    pub token: String,
    pub lan_enabled: bool,
}

impl OpdsAccess {
    /// Base URL: this computer's LAN address when LAN sharing is on, `localhost` otherwise.
    pub fn base_url(&self) -> String {
        let host = if self.lan_enabled {
            lan_ip_address()
                .map(|ip| ip.to_string())
                .unwrap_or_else(|| "localhost".to_string())
        } else {
            "localhost".to_string()
        };
        format!("http://{host}:{}", self.port)
    }

    /// Web Companion URL; the `?token=` is exchanged for a session cookie on first visit.
    pub fn web_url(&self) -> String {
        format!("{}/?token={}", self.base_url(), self.token)
    }

    /// Web Companion URL for a browser on this computer.
    pub fn local_web_url(&self) -> String {
        format!("http://localhost:{}/?token={}", self.port, self.token)
    }

    /// OPDS catalog URL (readers authenticate with any user name and the token as password).
    pub fn opds_url(&self) -> String {
        format!("{}/opds", self.base_url())
    }
}

/// Best-effort LAN address of this computer (no packet is sent: UDP `connect` only picks a route).
pub fn lan_ip_address() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:80").ok()?;
    socket
        .local_addr()
        .ok()
        .map(|a| a.ip())
        .filter(|ip| !ip.is_loopback())
}

#[derive(Clone)]
pub struct OpdsServer {
    book_service: BookService,
}

impl OpdsServer {
    pub fn new(book_service: BookService) -> Self {
        Self { book_service }
    }

    pub fn router(book_service: BookService) -> Router {
        Self::router_with_token(book_service, None)
    }

    pub fn router_with_token(book_service: BookService, auth_token: Option<String>) -> Router {
        Self::router_with_services(book_service, None, auth_token)
    }

    pub fn router_with_services(
        book_service: BookService,
        sync_service: Option<Arc<SyncService>>,
        auth_token: Option<String>,
    ) -> Router {
        let shared = Arc::new(book_service);
        let expected_token = Arc::new(auth_token.filter(|t| !t.trim().is_empty()));
        // Explicit CORS allowlist (`VELLUM_OPDS_CORS_ORIGINS`, comma separated). The Web Companion is
        // served from the same origin and needs none, so by default no cross-origin site is allowed.
        // (`VELLUM_CORS_ORIGINS` is accepted as a legacy alias.)
        let allowed_origins: Vec<HeaderValue> = std::env::var("VELLUM_OPDS_CORS_ORIGINS")
            .or_else(|_| std::env::var("VELLUM_CORS_ORIGINS"))
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|o| !o.is_empty())
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        let cors = CorsLayer::new()
            .allow_origin(AllowOrigin::list(allowed_origins))
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::OPTIONS])
            .allow_headers([
                CONTENT_TYPE,
                AUTHORIZATION,
                HeaderName::from_static("x-vellum-user"),
            ]);

        let protected = Router::new()
            // 1. Web Companion & Mobile Reader UI
            .route("/", get(web_api::web_library_handler))
            .route("/read/{id}", get(web_api::web_reader_handler))
            // 2. REST API for Web & Mobile Clients
            .route("/api/status", get(web_api::api_status_handler))
            .route("/api/users", get(web_api::api_users_handler))
            .route("/api/stats", get(web_api::api_stats_handler))
            .route("/api/sync/status", get(web_api::api_sync_status_handler))
            .route("/api/sync", post(web_api::api_sync_now_handler))
            .route("/api/i18n", get(web_api::api_i18n_handler))
            .route("/api/export", get(web_api::api_export_handler))
            .route(
                "/api/search-content",
                get(web_api::api_search_content_handler),
            )
            .route("/api/books", get(web_api::api_books_handler))
            .route(
                "/api/books/upload",
                post(web_api::api_book_upload_handler)
                    .layer(DefaultBodyLimit::max(256 * 1024 * 1024)),
            )
            .route("/api/books/{id}", get(web_api::api_book_detail_handler))
            .route(
                "/api/books/{id}/metadata",
                post(web_api::api_book_metadata_handler),
            )
            .route(
                "/api/books/{id}/notes",
                get(web_api::api_book_notes_handler),
            )
            .route("/api/books/{id}/cover", get(xml_feed::cover_handler))
            .route("/api/books/{id}/toc", get(web_api::api_book_toc_handler))
            .route(
                "/api/books/{id}/chapter/{idx}",
                get(web_api::api_book_chapter_handler),
            )
            .route(
                "/api/books/{id}/progress",
                post(web_api::api_book_progress_handler),
            )
            .route(
                "/api/books/{id}/download/{format}",
                get(xml_feed::download_handler),
            )
            .route(
                "/api/books/{id}/audio",
                get(web_api::api_book_audio_handler),
            )
            // 3. OPDS 1.2 Catalog Feed (for KOReader, Moon+, etc.)
            .route("/opds", get(xml_feed::root_catalog_handler))
            .route("/opds/books", get(xml_feed::books_catalog_handler))
            .route("/opds/covers/{id}", get(xml_feed::cover_handler))
            .route(
                "/opds/download/{id}/{format}",
                get(xml_feed::download_handler),
            )
            // 4. KOReader Progress Sync API
            .route("/users/auth", get(koreader_sync::users_auth_handler))
            .route("/users/create", post(koreader_sync::users_create_handler))
            .route("/syncs/progress", put(koreader_sync::put_progress_handler))
            .route(
                "/syncs/progress/{document}",
                get(koreader_sync::get_progress_handler),
            )
            .layer(Extension(sync_service))
            .layer(middleware::from_fn_with_state(
                expected_token,
                auth_and_security_headers,
            ))
            .with_state(shared);

        Router::new()
            .route("/api/v1/health", get(health_handler))
            .merge(protected)
            .layer(cors)
    }

    pub async fn run_server(book_service: BookService, port: u16) -> VellumResult<()> {
        Self::run_server_on(book_service, DEFAULT_BIND_HOST, port).await
    }

    pub async fn run_server_on(
        book_service: BookService,
        host: &str,
        port: u16,
    ) -> VellumResult<()> {
        let token = std::env::var("VELLUM_OPDS_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty());
        Self::run_server_with_token_on(book_service, host, port, token).await
    }

    pub async fn run_server_with_token(
        book_service: BookService,
        port: u16,
        auth_token: Option<String>,
    ) -> VellumResult<()> {
        Self::run_server_with_token_on(book_service, DEFAULT_BIND_HOST, port, auth_token).await
    }

    pub async fn run_server_with_token_on(
        book_service: BookService,
        host: &str,
        port: u16,
        auth_token: Option<String>,
    ) -> VellumResult<()> {
        Self::run_server_with_services_on(book_service, None, host, port, auth_token).await
    }

    pub async fn run_server_with_services_on(
        book_service: BookService,
        sync_service: Option<Arc<SyncService>>,
        host: &str,
        port: u16,
        auth_token: Option<String>,
    ) -> VellumResult<()> {
        let ip: IpAddr = host
            .parse()
            .unwrap_or_else(|_| IpAddr::from([127, 0, 0, 1]));
        let app = Self::router_with_services(book_service, sync_service, auth_token);
        let addr = SocketAddr::new(ip, port);
        let listener = tokio::net::TcpListener::bind(addr).await?;
        axum::serve(listener, app).await?;
        Ok(())
    }

    pub async fn start(&self, port: u16) -> VellumResult<()> {
        Self::run_server(self.book_service.clone(), port).await
    }
}

async fn health_handler() -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (
                axum::http::header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                axum::http::header::X_FRAME_OPTIONS,
                HeaderValue::from_static("SAMEORIGIN"),
            ),
        ],
        axum::Json(serde_json::json!({
            "status": "ok",
            "service": "vellum"
        })),
    )
}

/// Streams a file from disk (with HTTP `Range` support) instead of loading it in memory.
pub(super) async fn serve_file(
    path: &std::path::Path,
    mime: Option<&str>,
    content_disposition: Option<&str>,
    req_headers: HeaderMap,
) -> Response {
    use tower::ServiceExt;

    let mut req = Request::new(axum::body::Body::empty());
    for name in [axum::http::header::RANGE, axum::http::header::IF_RANGE] {
        if let Some(v) = req_headers.get(&name) {
            req.headers_mut().insert(name, v.clone());
        }
    }
    let Ok(resp) = tower_http::services::ServeFile::new(path)
        .oneshot(req)
        .await;
    let mut resp = resp.map(axum::body::Body::new);
    if resp.status().is_success() {
        if let Some(ct) = mime.and_then(|m| HeaderValue::from_str(m).ok()) {
            resp.headers_mut().insert(CONTENT_TYPE, ct);
        }
        if let Some(disp) = content_disposition.and_then(|d| HeaderValue::from_str(d).ok()) {
            resp.headers_mut()
                .insert(axum::http::header::CONTENT_DISPOSITION, disp);
        }
    }
    resp.into_response()
}

pub(super) async fn run_blocking<F, T>(f: F) -> Result<T, StatusCode>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Constant-time string comparison, so the token cannot be guessed byte by byte from timings.
fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Checks the token presented by the client, from (in order): `Authorization: Bearer`,
/// `Authorization: Basic` password (OPDS readers such as KOReader), KOReader Progress Sync
/// `x-auth-key` (raw or MD5 of the token), the session cookie, or the `?token=` query parameter
/// (GET/HEAD only).
/// Returns `(authorized, upgrade_to_session_cookie)`.
fn request_is_authorized(headers: &HeaderMap, query: Option<&str>, token: &str) -> (bool, bool) {
    let auth = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
    if let Some(t) = auth.and_then(|s| s.strip_prefix("Bearer ")) {
        if constant_time_eq(t.trim(), token) {
            return (true, false);
        }
    }
    if let Some(b64) = auth.and_then(|s| s.strip_prefix("Basic ")) {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok());
        if let Some((_, password)) = decoded.as_deref().and_then(|d| d.split_once(':')) {
            if constant_time_eq(password, token) {
                return (true, false);
            }
        }
    }
    if let Some(key) = headers.get("x-auth-key").and_then(|v| v.to_str().ok()) {
        let md5_hex: String = Md5::digest(token.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if constant_time_eq(key, token) || constant_time_eq(&key.to_ascii_lowercase(), &md5_hex) {
            return (true, false);
        }
    }
    let cookie_ok = headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().strip_prefix(SESSION_COOKIE)?.strip_prefix('='))
        .any(|t| constant_time_eq(t, token));
    if cookie_ok {
        return (true, false);
    }
    let query_ok = query.is_some_and(|q| {
        q.split('&')
            .filter_map(|pair| pair.strip_prefix("token="))
            .any(|t| constant_time_eq(t, token))
    });
    // A valid `?token=` upgrades the browser to a session cookie so the Web Companion's own
    // requests (fetch, links, images) are authenticated without repeating the token in URLs.
    (query_ok, query_ok)
}

/// Rejects cross-site state-changing requests: when a browser sends an `Origin`, it must match `Host`.
fn is_cross_site_write(req: &Request) -> bool {
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        return false;
    }
    let Some(origin) = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let host = req
        .headers()
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let origin_host = origin
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(origin)
        .trim_end_matches('/');
    !origin_host.eq_ignore_ascii_case(host)
}

/// Strips the query string (which may carry `?token=`) before a URI is written to the logs.
fn redact_uri_for_log(uri: &axum::http::Uri) -> String {
    match uri.query() {
        Some(_) => format!("{}?[REDACTED]", uri.path()),
        None => uri.path().to_string(),
    }
}

async fn auth_and_security_headers(
    State(expected_token): State<Arc<Option<String>>>,
    req: Request,
    next: Next,
) -> Response {
    if is_cross_site_write(&req) {
        return (StatusCode::FORBIDDEN, "Cross-site request refused").into_response();
    }

    let mut set_session_cookie = None;
    if let Some(ref token) = *expected_token {
        // `?token=` (which can leak through history or logs) is only accepted for reads
        let query = matches!(*req.method(), Method::GET | Method::HEAD)
            .then(|| req.uri().query())
            .flatten();
        let (authorized, upgrade_to_cookie) = request_is_authorized(req.headers(), query, token);
        if !authorized {
            tracing::warn!(
                method = %req.method(),
                uri = %redact_uri_for_log(req.uri()),
                "Unauthorized HTTP request"
            );
            return (
                StatusCode::UNAUTHORIZED,
                [(
                    axum::http::header::WWW_AUTHENTICATE,
                    "Basic realm=\"Vellum\", Bearer realm=\"Vellum\"",
                )],
                "Unauthorized",
            )
                .into_response();
        }
        if upgrade_to_cookie {
            set_session_cookie = HeaderValue::from_str(&format!(
                "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict"
            ))
            .ok();
        }
    }

    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        axum::http::header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"),
    );
    headers.insert(
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    );
    // HTML pages carry their own nonce-based CSP (web_api); everything else gets a locked-down one
    if !headers.contains_key(axum::http::header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            axum::http::header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'self'"),
        );
    }
    if let Some(cookie) = set_session_cookie {
        headers.append(SET_COOKIE, cookie);
    }
    resp
}
