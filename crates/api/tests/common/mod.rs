//! Test harness: a real app on a fresh temporary database, driven in-process.
#![allow(dead_code)]

use std::path::PathBuf;

use althing_api::{ApiConfig, AppState, app, csrf::CSRF_HEADER};
use althing_storage::{Db, DbConfig};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use tower::ServiceExt;

pub struct TestApp {
    _dir: tempfile::TempDir,
    router: Router,
    pub state: AppState,
    pub media_dir: PathBuf,
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl TestResponse {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// `althing_session=<token>` from the `Set-Cookie` header, ready to send back.
    pub fn session_cookie(&self) -> Option<String> {
        let set_cookie = self.headers.get(header::SET_COOKIE)?.to_str().ok()?;
        let pair = set_cookie.split(';').next()?.trim().to_owned();
        pair.starts_with("althing_session=").then_some(pair)
    }

    /// The `field` names reported in a validation error.
    pub fn error_fields(&self) -> Vec<String> {
        self.json()["error"]["fields"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|f| f["field"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl TestApp {
    pub async fn new() -> Self {
        Self::with_config(|_| {}).await
    }

    /// A fresh app enforcing `rate_limits` (other tests run without limits:
    /// they sign up many users from the same "address").
    pub async fn with_limits(rate_limits: althing_api::RateLimits) -> Self {
        Self::with_config(move |config| config.rate_limits = rate_limits).await
    }

    /// A fresh app, with test defaults changed by `configure`.
    pub async fn with_config(configure: impl FnOnce(&mut ApiConfig)) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let media_dir = dir.path().join("media");
        let (db, _writer_task) = Db::open(&DbConfig {
            path: dir.path().join("test.db"),
            read_pool_size: 2,
        })
        .await
        .expect("open db");
        let mut config = ApiConfig {
            media_dir: media_dir.clone(),
            secure_cookies: false,
            search_dir: dir.path().join("search"),
            analytics_dir: dir.path().join("analytics"),
            trust_proxy: false,
            rate_limits: althing_api::RateLimits::unlimited(),
            // Tests serve pages to preview from 127.0.0.1.
            allow_private_links: true,
        };
        configure(&mut config);
        let state = AppState::new(db, config).expect("open app state");
        Self {
            router: app(state.clone(), None),
            state,
            media_dir,
            _dir: dir,
        }
    }

    /// Runs the outbox dispatcher until every pending event is handled (the
    /// server does this in the background).
    pub async fn dispatch(&self) -> usize {
        althing_api::dispatcher::drain(&self.state)
            .await
            .expect("dispatch")
    }

    /// Brings the search index up to date (the server does this in the
    /// background).
    pub async fn index(&self) {
        althing_api::discovery::sync_search(&self.state)
            .await
            .expect("index");
    }

    /// Takes an analytics snapshot (the server does this every few minutes).
    pub async fn snapshot(&self) {
        althing_api::discovery::snapshot(&self.state)
            .await
            .expect("snapshot");
    }

    /// Serves the app on a real local port (for WebSocket tests). Returns
    /// `host:port`.
    pub async fn serve(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address").to_string();
        let router = self.router.clone();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    }

    pub async fn send(&self, request: Request<Body>) -> TestResponse {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), 20 * 1024 * 1024)
            .await
            .expect("body")
            .to_vec();
        TestResponse {
            status,
            headers,
            body,
        }
    }

    /// A JSON request as the real frontend sends it (with the CSRF header).
    pub async fn json(
        &self,
        method: Method,
        uri: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> TestResponse {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(CSRF_HEADER, "1");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => builder.body(Body::empty()),
        };
        self.send(request.expect("request")).await
    }

    pub async fn get(&self, uri: &str, cookie: Option<&str>) -> TestResponse {
        self.json(Method::GET, uri, cookie, None).await
    }

    /// Signs up `username` and returns the session cookie.
    pub async fn signup(&self, username: &str) -> String {
        let response = self
            .json(
                Method::POST,
                "/api/v1/auth/signup",
                None,
                Some(json!({
                    "username": username,
                    "email": format!("{}@example.com", username.to_lowercase()),
                    "display_name": format!("{username} Test"),
                    "password": "correct horse battery",
                })),
            )
            .await;
        assert_eq!(
            response.status,
            StatusCode::CREATED,
            "signup failed: {:?}",
            response.json()
        );
        response.session_cookie().expect("session cookie")
    }

    /// Uploads `bytes` as a multipart `file` field.
    pub async fn upload(&self, uri: &str, cookie: &str, bytes: &[u8]) -> TestResponse {
        self.upload_with(uri, cookie, bytes, &[]).await
    }

    /// Uploads `bytes` as a multipart `file` field, plus text `fields`.
    pub async fn upload_with(
        &self,
        uri: &str,
        cookie: &str,
        bytes: &[u8],
        fields: &[(&str, &str)],
    ) -> TestResponse {
        const BOUNDARY: &str = "althing-test-boundary";
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend_from_slice(
                format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                )
                .as_bytes(),
            );
        }
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"upload\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());

        let request = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(CSRF_HEADER, "1")
            .header(header::COOKIE, cookie)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .body(Body::from(body))
            .expect("request");
        self.send(request).await
    }
}

/// A small PNG for upload tests.
pub fn sample_png(width: u32, height: u32) -> Vec<u8> {
    let buffer = image::ImageBuffer::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(buffer)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}
