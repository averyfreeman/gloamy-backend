//! Host-owner settings authentication for the shared gateway.

use super::super::auth::extract_request_token;
use super::SharedState;
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExchangeRequest {
    code: String,
}

pub(super) async fn exchange(
    State(state): State<SharedState>,
    body: Result<Json<ExchangeRequest>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) if !request.code.trim().is_empty() => request,
        _ => return error(StatusCode::BAD_REQUEST, "An owner code is required"),
    };
    let Some(session) = state.owner_access.exchange(&request.code) else {
        return error(StatusCode::UNAUTHORIZED, "Owner code is invalid or expired");
    };
    Json(json!({
        "access_token": session.access_token,
        "expires_at": session.expires_at,
    }))
    .into_response()
}

pub(super) async fn session(State(state): State<SharedState>, headers: HeaderMap) -> Response {
    let authenticated = bearer(&headers)
        .and_then(|token| state.owner_access.authenticate(token))
        .is_some();
    if authenticated {
        Json(json!({ "authenticated": true })).into_response()
    } else {
        error(
            StatusCode::UNAUTHORIZED,
            "Owner settings session is required",
        )
    }
}

pub(super) async fn logout(State(state): State<SharedState>, headers: HeaderMap) -> Response {
    let Some(token) = bearer(&headers) else {
        return error(
            StatusCode::UNAUTHORIZED,
            "Owner settings session is required",
        );
    };
    if state.owner_access.revoke(token) {
        Json(json!({ "logged_out": true })).into_response()
    } else {
        error(
            StatusCode::UNAUTHORIZED,
            "Owner settings session is expired or revoked",
        )
    }
}

pub(super) async fn integrations(State(state): State<SharedState>, headers: HeaderMap) -> Response {
    let Some(token) = extract_request_token(&headers) else {
        return error(StatusCode::UNAUTHORIZED, "An employee session is required");
    };
    match state.sessions.inspect(token) {
        Ok(Some(_)) => {}
        Ok(None) => return error(StatusCode::UNAUTHORIZED, "An employee session is required"),
        Err(error) => return super::storage_error(error),
    }

    let config = state.config.lock().clone();
    let codex_connected = match crate::gateway::codex::is_connected(&config).await {
        Ok(connected) => connected,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Unable to read provider credential state",
            );
        }
    };
    let integrations = crate::integrations::registry::all_integrations()
        .into_iter()
        .filter(|entry| matches!(entry.id, "openai-api" | "openai-codex"))
        .map(|entry| {
            let connected = if entry.id == "openai-codex" {
                codex_connected
            } else {
                crate::gateway::openai_api::status(&config).configured
            };
            let status = if entry.id == "openai-codex" && connected {
                crate::integrations::IntegrationStatus::Active
            } else {
                (entry.status_fn)(&config)
            };
            let mut value = json!({
                "id": entry.id,
                "implementation_type": entry.implementation_type,
                "name": entry.name,
                "description": entry.description,
                "category": entry.category,
                "status": status,
                "connected": connected,
            });
            if let Some(capability) = entry.setup_capability {
                if let Some(handler) =
                    crate::integrations::setup::IntegrationSetupDispatcher::resolve(
                        entry.id, capability,
                    )
                {
                    value["setup_capability"] = json!(handler.capability);
                }
            }
            value
        })
        .collect::<Vec<_>>();
    Json(json!({ "integrations": integrations })).into_response()
}

pub(super) fn principal(state: &SharedState, headers: &HeaderMap) -> Result<String, Response> {
    let Some(token) = bearer(headers) else {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "A host-owner settings session is required",
        ));
    };
    state.owner_access.authenticate(token).ok_or_else(|| {
        error(
            StatusCode::UNAUTHORIZED,
            "Owner settings session is expired or revoked",
        )
    })
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        gateway::shared::router,
        security::{employee_sessions::EmployeeSessions, owner_access::OwnerAccess},
    };
    use axum::{body::Body, http::Request};
    use std::sync::Arc;
    use tempfile::tempdir;
    use tower::ServiceExt;

    #[tokio::test]
    async fn employee_bearer_cannot_exchange_or_use_owner_routes() {
        let temp = tempdir().unwrap();
        let sessions = Arc::new(EmployeeSessions::open(temp.path()).unwrap());
        let owner_access = Arc::new(OwnerAccess::new());
        let app = router(sessions, owner_access.clone(), Config::default());
        let grant = owner_access.issue_code();
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/auth/owner/exchange")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({ "code": grant.code }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let token = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let token: serde_json::Value = serde_json::from_slice(&token).unwrap();
        let token = token["access_token"].as_str().unwrap();

        let employee_settings = app
            .clone()
            .oneshot(
                Request::get("/api/integrations/openai-codex/models")
                    .header("authorization", "Bearer employee-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(employee_settings.status(), StatusCode::UNAUTHORIZED);

        let employee_request = app
            .oneshot(
                Request::get("/api/auth/owner/session")
                    .header("authorization", "Bearer employee-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(employee_request.status(), StatusCode::UNAUTHORIZED);

        let owner_request = router(
            Arc::new(EmployeeSessions::open(temp.path()).unwrap()),
            owner_access,
            Config::default(),
        )
        .oneshot(
            Request::get("/api/auth/owner/session")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(owner_request.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn shared_integrations_catalog_contains_only_openai_auth_choices() {
        let temp = tempdir().unwrap();
        let sessions = Arc::new(EmployeeSessions::open(temp.path()).unwrap());
        let invitation = sessions.invite(None).unwrap().unwrap();
        let (employee_token, _) = sessions
            .redeem(&invitation.code, "web", 3600)
            .unwrap()
            .unwrap();
        let owner_access = Arc::new(OwnerAccess::new());
        let mut config = Config::default();
        config.config_path = temp.path().join("config.toml");
        config.workspace_dir = temp.path().to_path_buf();
        let app = router(sessions, owner_access, config);

        let response = app
            .oneshot(
                Request::get("/api/integrations")
                    .header("authorization", format!("Bearer {employee_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 16 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let integrations = body["integrations"].as_array().unwrap();
        let ids = integrations
            .iter()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids, ["openai-api", "openai-codex"].into());
        assert!(integrations.iter().any(|entry| {
            entry["id"] == "openai-codex"
                && entry["connected"] == false
                && entry["setup_capability"] == "oauth_device_code"
        }));
        assert!(
            integrations
                .iter()
                .all(|entry| !entry.as_object().unwrap().contains_key("api_key"))
        );
    }

    #[tokio::test]
    async fn shared_openai_api_key_changes_require_owner_and_never_return_the_key() {
        let temp = tempdir().unwrap();
        let sessions = Arc::new(EmployeeSessions::open(temp.path()).unwrap());
        let invitation = sessions.invite(None).unwrap().unwrap();
        let (employee_token, _) = sessions
            .redeem(&invitation.code, "web", 3600)
            .unwrap()
            .unwrap();
        let owner_access = Arc::new(OwnerAccess::new());
        let owner_code = owner_access.issue_code();
        let owner_token = owner_access
            .exchange(&owner_code.code)
            .unwrap()
            .access_token;
        let mut config = Config::default();
        config.config_path = temp.path().join("config.toml");
        config.workspace_dir = temp.path().to_path_buf();
        let app = router(sessions, owner_access, config);

        let denied = app
            .clone()
            .oneshot(
                Request::put("/api/integrations/openai-api/credential")
                    .header("authorization", format!("Bearer {employee_token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"api_key":"sk-fixture-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

        let denied_verification = app
            .clone()
            .oneshot(
                Request::post("/api/integrations/openai-api/credential/verify")
                    .header("authorization", format!("Bearer {employee_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied_verification.status(), StatusCode::UNAUTHORIZED);

        let saved = app
            .clone()
            .oneshot(
                Request::put("/api/integrations/openai-api/credential")
                    .header("authorization", format!("Bearer {owner_token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"api_key":"sk-fixture-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(saved.status(), StatusCode::OK);
        let body = axum::body::to_bytes(saved.into_body(), 4096).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["configured"], true);
        assert_eq!(body["source"], "config");
        assert_eq!(body["restart_required"], false);
        assert!(!body.to_string().contains("sk-fixture-secret"));

        let removed = app
            .oneshot(
                Request::delete("/api/integrations/openai-api/credential")
                    .header("authorization", format!("Bearer {owner_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(removed.status(), StatusCode::OK);
        let body = axum::body::to_bytes(removed.into_body(), 4096)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["configured"], false);
        assert_eq!(body["source"], "none");
    }
}
