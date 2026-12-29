use axum::body::Body;
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use std::time::Duration;
use tracing::warn;

/// Attaches hardened security headers to every HTTP response.
pub async fn security_headers(req: Request<Body>, next: Next) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(HeaderValue::from_static("nosniff"));
    headers
        .entry(header::X_FRAME_OPTIONS)
        .or_insert(HeaderValue::from_static("DENY"));
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert(HeaderValue::from_static("same-origin"));
    headers
        .entry("permissions-policy")
        .or_insert(HeaderValue::from_static(
            "camera=(), microphone=(), geolocation=()",
        ));
    headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(
        "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'self'",
    ));
    res
}

/// Validates `Origin` on mutating requests (POST/PUT/DELETE/PATCH) to defend against CSRF.
/// Requests without an `Origin` header (e.g. curl/PAT clients) or matching the `Host` header pass.
pub async fn csrf_origin_check(req: Request<Body>, next: Next) -> Response {
    let method = req.method().clone();
    let is_mutating = matches!(
        method,
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    );
    if is_mutating {
        if let (Some(origin), Some(host)) = (
            req.headers()
                .get(header::ORIGIN)
                .and_then(|v| v.to_str().ok()),
            req.headers()
                .get("x-forwarded-host")
                .or_else(|| req.headers().get(header::HOST))
                .and_then(|v| v.to_str().ok()),
        ) {
            let origin_host = origin
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap_or("");
            if !origin_host.eq_ignore_ascii_case(host) {
                return (
                    StatusCode::FORBIDDEN,
                    axum::Json(
                        json!({ "error": "cross-origin request blocked (CSRF protection)" }),
                    ),
                )
                    .into_response();
            }
        }
    }
    next.run(req).await
}

/// Checks if the request arrived over HTTPS (either directly or behind a TLS-terminating proxy).
pub fn is_https(headers: &axum::http::HeaderMap, tls_enabled: bool) -> bool {
    if tls_enabled {
        return true;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|p| p.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

/// Sends a JSON alert payload to an HTTP/HTTPS webhook URL with a 10s timeout.
/// Compatible with Slack, Discord (via `content`), Ntfy, Gotify, and custom receivers.
pub async fn dispatch_webhook(url: String, title: String, detail: String, severity: String) {
    let payload = json!({
        "source": "dockhand",
        "severity": severity,
        "title": title,
        "detail": detail,
        "text": format!("[Dockhand {severity}] {title} — {detail}"),
        "content": format!("**[Dockhand {severity}]** {title} — {detail}"),
    })
    .to_string();

    let result = tokio::time::timeout(Duration::from_secs(10), async move {
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .build();
        let client: hyper_util::client::legacy::Client<_, String> =
            hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
                .build(https);
        let req = hyper::Request::builder()
            .method(hyper::Method::POST)
            .uri(&url)
            .header(hyper::header::CONTENT_TYPE, "application/json")
            .header(
                hyper::header::USER_AGENT,
                concat!("dockhand/", env!("CARGO_PKG_VERSION")),
            )
            .body(payload)?;
        let resp = client.request(req).await?;
        let status = resp.status();
        if !status.is_success() {
            warn!(%status, "alert webhook returned non-2xx status");
        }
        Ok::<_, anyhow::Error>(())
    })
    .await;

    if let Err(e) = result {
        warn!(error = %e, "alert webhook timed out");
    } else if let Ok(Err(e)) = result {
        warn!(error = %e, "alert webhook dispatch failed");
    }
}
