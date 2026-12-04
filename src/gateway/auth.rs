//! Gateway authentication, pairing, and session handshake handlers.

use super::{AppState, RATE_LIMIT_WINDOW_SECS, client_key_from_request};
use crate::config::Config;
use crate::security::pairing::PairingGuard;
use anyhow::{Context, Result};
use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Json},
};
use parking_lot::Mutex;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

/// Whether an unauthenticated request comes from a local desktop or browser UI.
///
/// Loopback alone is insufficient because any webpage can try to reach a local
/// service. Require a local browser origin (or same-origin fetch metadata when
/// browsers omit Origin) as well as a loopback TCP peer.
pub(crate) fn is_local_ui_request(peer_addr: SocketAddr, headers: &HeaderMap) -> bool {
    if !is_loopback_ip(peer_addr.ip()) {
        return false;
    }

    let origins = headers.get_all(header::ORIGIN);
    if origins.iter().count() > 1 {
        return false;
    }
    if let Some(origin) = origins.iter().next() {
        return origin
            .to_str()
            .is_ok_and(|origin| is_local_ui_url(origin, true));
    }

    let referers = headers.get_all(header::REFERER);
    if referers.iter().count() > 1 {
        return false;
    }
    if let Some(referer) = referers.iter().next() {
        return referer
            .to_str()
            .is_ok_and(|referer| is_local_ui_url(referer, false));
    }

    headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|site| site.eq_ignore_ascii_case("same-origin"))
}

pub(crate) fn extract_request_token(headers: &HeaderMap) -> Option<&str> {
    if let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return Some(token);
    }

    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies
                .split(';')
                .map(str::trim)
                .find_map(|kv| kv.strip_prefix("gloamy_session="))
        })
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

pub(crate) fn request_is_authenticated(
    pairing: &PairingGuard,
    peer_addr: SocketAddr,
    headers: &HeaderMap,
) -> bool {
    if !pairing.require_pairing() || is_local_ui_request(peer_addr, headers) {
        return true;
    }

    extract_request_token(headers).is_some_and(|token| pairing.is_authenticated(token))
}

fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback(),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|mapped| mapped.is_loopback())
        }
    }
}

fn is_local_ui_url(value: &str, origin_only: bool) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if origin_only
        && (!url.path().is_empty() && url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some())
    {
        return false;
    }

    let host = url.host_str().unwrap_or_default();
    let local_host = host == "localhost"
        || host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host)
            .parse::<IpAddr>()
            .is_ok_and(is_loopback_ip);

    if url.scheme() == "tauri" {
        return origin_only && host == "localhost" && url.port().is_none();
    }

    matches!(url.scheme(), "http" | "https") && local_host
}

/// POST /pair — exchange one-time code for bearer token
#[axum::debug_handler]
pub(crate) async fn handle_pair(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let rate_key =
        client_key_from_request(Some(peer_addr), &headers, state.trust_forwarded_headers);
    if !state.rate_limiter.allow_pair(&rate_key) {
        tracing::warn!("/pair rate limit exceeded");
        let err = serde_json::json!({
            "error": "Too many pairing requests. Please retry later.",
            "retry_after": RATE_LIMIT_WINDOW_SECS,
        });
        return (StatusCode::TOO_MANY_REQUESTS, Json(err));
    }

    let code = headers
        .get("X-Pairing-Code")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    match state.pairing.try_pair(code, &rate_key).await {
        Ok(Some(token)) => {
            tracing::info!("🔐 New client paired successfully");
            let _config_write = state.config_update_lock.lock().await;
            if let Err(err) = persist_pairing_tokens(state.config.clone(), &state.pairing).await {
                tracing::error!("🔐 Pairing succeeded but token persistence failed: {err:#}");
                let body = serde_json::json!({
                    "paired": true,
                    "persisted": false,
                    "token": token,
                    "message": "Paired for this process, but failed to persist token to config.toml. Check config path and write permissions.",
                });
                return (StatusCode::OK, Json(body));
            }

            let body = serde_json::json!({
                "paired": true,
                "persisted": true,
                "token": token,
                "message": "Save this token — use it as Authorization: Bearer <token>"
            });
            (StatusCode::OK, Json(body))
        }
        Ok(None) => {
            tracing::warn!("🔐 Pairing attempt with invalid code");
            let err = serde_json::json!({"error": "Invalid pairing code"});
            (StatusCode::FORBIDDEN, Json(err))
        }
        Err(lockout_secs) => {
            tracing::warn!(
                "🔐 Pairing locked out — too many failed attempts ({lockout_secs}s remaining)"
            );
            let err = serde_json::json!({
                "error": format!("Too many failed attempts. Try again in {lockout_secs}s."),
                "retry_after": lockout_secs
            });
            (StatusCode::TOO_MANY_REQUESTS, Json(err))
        }
    }
}

#[derive(serde::Deserialize, Default)]
pub(crate) struct AuthLoginRequest {
    pub(crate) ttl_secs: Option<u64>,
    pub(crate) client: Option<String>,
}

/// POST /api/auth/login — handshake via `X-Pairing-Code`, `Authorization: Bearer`, or local UI origin.
/// Issues a bounded session token and sets an `HttpOnly` `gloamy_session` cookie.
pub(crate) async fn handle_auth_login(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Option<Json<AuthLoginRequest>>,
) -> impl IntoResponse {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let client_label = req.client.as_deref().unwrap_or("client");
    let default_ttl = if client_label.starts_with("mobile") {
        60 * 60 * 24 * 30 // 30 days for mobile device sessions
    } else {
        60 * 60 * 24 // 24 hours for CLI/web sessions
    };
    let ttl_secs = req.ttl_secs.unwrap_or(default_ttl);

    let already_authed = !state.pairing.require_pairing()
        || is_local_ui_request(peer_addr, &headers)
        || extract_request_token(&headers).is_some_and(|t| state.pairing.is_valid_bearer_token(t));

    if !already_authed {
        let rate_key =
            client_key_from_request(Some(peer_addr), &headers, state.trust_forwarded_headers);
        if !state.rate_limiter.allow_pair(&rate_key) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                HeaderMap::new(),
                Json(serde_json::json!({
                    "error": "Too many login/pairing attempts. Please retry later.",
                    "retry_after": RATE_LIMIT_WINDOW_SECS,
                })),
            );
        }

        let code = headers
            .get("X-Pairing-Code")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");

        match state.pairing.try_pair(code, &rate_key).await {
            Ok(Some(_persistent_token)) => {
                let _config_write = state.config_update_lock.lock().await;
                let _ = persist_pairing_tokens(state.config.clone(), &state.pairing).await;
            }
            Ok(None) => {
                return (
                    StatusCode::UNAUTHORIZED,
                    HeaderMap::new(),
                    Json(serde_json::json!({
                        "error": "Unauthorized — provide valid X-Pairing-Code or Authorization: Bearer <token>"
                    })),
                );
            }
            Err(lockout_secs) => {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    HeaderMap::new(),
                    Json(serde_json::json!({
                        "error": format!("Too many failed attempts. Try again in {lockout_secs}s."),
                        "retry_after": lockout_secs,
                    })),
                );
            }
        }
    }

    let (session_token, info) = state.pairing.create_session(ttl_secs, client_label);
    let mut resp_headers = HeaderMap::new();
    if let Ok(cookie_val) = axum::http::HeaderValue::from_str(&format!(
        "gloamy_session={session_token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={}",
        info.ttl_secs
    )) {
        resp_headers.insert(header::SET_COOKIE, cookie_val);
    }

    (
        StatusCode::OK,
        resp_headers,
        Json(serde_json::json!({
            "paired": true,
            "token": session_token,
            "expires_at": info.expires_at,
            "ttl_secs": info.ttl_secs,
            "client": info.client,
        })),
    )
}

/// GET /api/auth/session — inspect current session status.
pub(crate) async fn handle_auth_session(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !request_is_authenticated(&state.pairing, peer_addr, &headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "authenticated": false })),
        );
    }

    if let Some(token) = extract_request_token(&headers) {
        if let Some(info) = state.pairing.session_info(token) {
            return (
                StatusCode::OK,
                Json(serde_json::json!({
                    "authenticated": true,
                    "expires_at": info.expires_at,
                    "ttl_secs": info.ttl_secs,
                    "client": info.client,
                })),
            );
        }
    }

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "authenticated": true,
            "expires_at": null,
            "ttl_secs": null,
            "client": "bearer_or_local_ui",
        })),
    )
}

/// POST /api/auth/logout — revoke active session token and clear cookie.
pub(crate) async fn handle_auth_logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let revoked =
        extract_request_token(&headers).is_some_and(|token| state.pairing.revoke_session(token));
    let mut resp_headers = HeaderMap::new();
    if let Ok(cookie_val) = axum::http::HeaderValue::from_str(
        "gloamy_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0",
    ) {
        resp_headers.insert(header::SET_COOKIE, cookie_val);
    }
    (
        StatusCode::OK,
        resp_headers,
        Json(serde_json::json!({ "logged_out": true, "revoked": revoked })),
    )
}

pub(crate) async fn persist_pairing_tokens(
    config: Arc<Mutex<Config>>,
    pairing: &PairingGuard,
) -> Result<()> {
    let paired_tokens = pairing.tokens();
    let mut updated_cfg = { config.lock().clone() };
    updated_cfg.gateway.paired_tokens = paired_tokens;
    updated_cfg
        .save()
        .await
        .context("Failed to persist paired tokens to config.toml")?;

    *config.lock() = updated_cfg;
    Ok(())
}
