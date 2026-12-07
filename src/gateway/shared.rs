//! Enrollment API for the shared daemon. Product routes require employee-aware
//! authorization before they can be mounted here.

use super::auth::{AuthLoginRequest, extract_request_token};
use crate::security::employee_sessions::EmployeeSessions;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;

const HEALTH: &str = "/health";
const OPENAPI: &str = "/api/openapi.json";
const LOGIN: &str = "/api/auth/login";
const SESSION: &str = "/api/auth/session";
const STATUS: &str = "/api/status";
const LOGOUT: &str = "/api/auth/logout";

pub(crate) fn router(sessions: Arc<EmployeeSessions>) -> Router {
    Router::new()
        .route(
            HEALTH,
            get(|| async {
                Json(json!({
                    "status": "ok", "pairing_required": true, "mode": "shared-enrollment"
                }))
            }),
        )
        .route(OPENAPI, get(|| async { Json(openapi()) }))
        .route(LOGIN, post(login))
        .route(SESSION, get(session))
        .route(STATUS, get(session))
        .route(LOGOUT, post(logout))
        .layer(middleware::from_fn(no_store))
        .with_state(sessions)
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn openapi() -> Value {
    let mut document = super::openapi::openapi_document();
    if let Some(paths) = document["paths"].as_object_mut() {
        paths.retain(|path, _| {
            [HEALTH, OPENAPI, LOGIN, SESSION, STATUS, LOGOUT].contains(&path.as_str())
        });
        paths[LOGIN]["post"]["summary"] = json!("Redeem a host-issued employee invitation");
        paths[LOGIN]["post"]["security"] = json!([{ "pairingCode": [] }]);
        paths[STATUS]["get"]["summary"] =
            json!("Inspect authentication on the shared enrollment daemon");
        paths[STATUS]["get"]["responses"] = paths[SESSION]["get"]["responses"].clone();
    }
    let schemas = &mut document["components"]["schemas"];
    for name in ["LoginResponse", "SessionResponse"] {
        if let Some(required) = schemas[name]["required"].as_array_mut() {
            required.push(json!("employee_id"));
        }
    }
    document
}

async fn login(
    State(sessions): State<Arc<EmployeeSessions>>,
    headers: HeaderMap,
    body: Option<Json<AuthLoginRequest>>,
) -> Response {
    let Some(code) = headers
        .get("X-Pairing-Code")
        .and_then(|value| value.to_str().ok())
    else {
        return invalid_invitation();
    };
    let req = body.map(|Json(value)| value).unwrap_or_default();
    let client = req.client.as_deref().unwrap_or("client");
    match sessions.redeem(code, client, req.ttl_secs.unwrap_or(86_400)) {
        Ok(Some((token, session))) => {
            let mut headers = HeaderMap::new();
            if let Ok(cookie) = HeaderValue::from_str(&format!(
                "gloamy_session={token}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age={}",
                session.ttl_secs
            )) {
                headers.insert(header::SET_COOKIE, cookie);
            }
            (
                StatusCode::OK,
                headers,
                Json(json!({
                    "paired": true,
                    "token": token,
                    "employee_id": session.employee_id,
                    "expires_at": session.expires_at,
                    "ttl_secs": session.ttl_secs,
                    "client": session.client,
                })),
            )
                .into_response()
        }
        Ok(None) => invalid_invitation(),
        Err(error) => storage_error(error),
    }
}

async fn session(State(sessions): State<Arc<EmployeeSessions>>, headers: HeaderMap) -> Response {
    if let Some(token) = extract_request_token(&headers) {
        match sessions.inspect(token) {
            Ok(Some(session)) => {
                return Json(json!({
                    "authenticated": true,
                    "employee_id": session.employee_id,
                    "expires_at": session.expires_at,
                    "ttl_secs": session.ttl_secs,
                    "client": session.client,
                }))
                .into_response();
            }
            Ok(None) => {}
            Err(error) => return storage_error(error),
        }
    }
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "authenticated": false })),
    )
        .into_response()
}

async fn logout(State(sessions): State<Arc<EmployeeSessions>>, headers: HeaderMap) -> Response {
    let revoked = match extract_request_token(&headers) {
        Some(token) => match sessions.logout(token) {
            Ok(revoked) => revoked,
            Err(error) => return storage_error(error),
        },
        None => false,
    };
    let clear_cookie = HeaderValue::from_static(
        "gloamy_session=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0",
    );
    (
        [(header::SET_COOKIE, clear_cookie)],
        Json(json!({ "logged_out": true, "revoked": revoked })),
    )
        .into_response()
}

fn invalid_invitation() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "a valid employee invitation is required" })),
    )
        .into_response()
}

fn storage_error(error: anyhow::Error) -> Response {
    tracing::error!(%error, "employee session store unavailable");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "employee session store unavailable" })),
    )
        .into_response()
}
