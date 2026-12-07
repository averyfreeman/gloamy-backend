//! Employee enrollment and text chat API for the shared daemon.

use super::auth::{AuthLoginRequest, extract_request_token};
use crate::{config::Config, security::employee_sessions::EmployeeSessions};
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

mod chat;

#[derive(Clone)]
struct SharedState {
    sessions: Arc<EmployeeSessions>,
    chat: Arc<chat::SharedChat>,
}

const HEALTH: &str = "/health";
const OPENAPI: &str = "/api/openapi.json";
const LOGIN: &str = "/api/auth/login";
const SESSION: &str = "/api/auth/session";
const STATUS: &str = "/api/status";
const LOGOUT: &str = "/api/auth/logout";
const CHAT: &str = "/api/chat";
const HISTORY: &str = "/api/history";
const THREAD: &str = "/api/session/{thread_id}";

pub(crate) fn router(sessions: Arc<EmployeeSessions>, config: Config) -> Router {
    let workspaces = config
        .config_path
        .with_file_name("employee-sessions")
        .join("workspaces");
    let state = SharedState {
        sessions,
        chat: Arc::new(chat::SharedChat::new(config, workspaces)),
    };
    Router::new()
        .route(
            HEALTH,
            get(|| async {
                Json(json!({
                    "status": "ok", "pairing_required": true, "mode": "shared-chat"
                }))
            }),
        )
        .route(OPENAPI, get(|| async { Json(openapi()) }))
        .route(LOGIN, post(login))
        .route(SESSION, get(session))
        .route(STATUS, get(session))
        .route(LOGOUT, post(logout))
        .route(CHAT, post(chat::send))
        .route(HISTORY, get(chat::history))
        .route(THREAD, get(chat::thread))
        .layer(middleware::from_fn(no_store))
        .with_state(state)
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
            [
                HEALTH, OPENAPI, LOGIN, SESSION, STATUS, LOGOUT, CHAT, HISTORY, THREAD,
            ]
            .contains(&path.as_str())
        });
        paths[LOGIN]["post"]["summary"] = json!("Redeem a host-issued employee invitation");
        paths[LOGIN]["post"]["security"] = json!([{ "pairingCode": [] }]);
        paths[STATUS]["get"]["summary"] = json!("Inspect authentication on the shared gateway");
        paths[STATUS]["get"]["responses"] = paths[SESSION]["get"]["responses"].clone();
        let chat = &mut paths[CHAT]["post"];
        chat["summary"] = json!("Send a text-only turn in an employee-owned conversation");
        chat["responses"]["409"] =
            json!({ "description": "A turn is already running on this thread" });
        chat["responses"]["429"] = json!({ "description": "Employee chat quota exceeded" });
        chat["responses"]["502"] = json!({ "description": "Model request failed" });
        chat["responses"]["503"] = json!({ "description": "Host's model provider is unavailable" });
        chat["responses"]["504"] = json!({ "description": "Model request timed out" });
        paths[HISTORY]["get"]["summary"] = json!("List the paired employee's conversations");
        paths[THREAD]["get"]["summary"] = json!("Read a conversation owned by the paired employee");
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
    State(SharedState { sessions, .. }): State<SharedState>,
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

async fn session(
    State(SharedState { sessions, .. }): State<SharedState>,
    headers: HeaderMap,
) -> Response {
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

async fn logout(
    State(SharedState { sessions, .. }): State<SharedState>,
    headers: HeaderMap,
) -> Response {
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
