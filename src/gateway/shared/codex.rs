//! OpenAI Codex setup endpoints for the host-owner settings token.

use super::{SharedState, owner};
use crate::gateway::codex as setup;
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

pub(super) async fn start(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
) -> Response {
    let owner_id = match owner::principal(&state, &headers) {
        Ok(owner) => owner,
        Err(response) => return response,
    };
    let config = state.config.lock().clone();
    match setup::start_setup(&state.codex_setup, &owner_id, &config).await {
        Ok(flow) => Json(flow).into_response(),
        Err(_) => error(
            StatusCode::BAD_GATEWAY,
            "Unable to start Codex authorization",
        ),
    }
}

pub(super) async fn inspect(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let owner_id = match owner::principal(&state, &headers) {
        Ok(owner) => owner,
        Err(response) => return response,
    };
    match setup::inspect_setup(&state.codex_setup, &id, &owner_id).await {
        Some(flow) => Json(flow).into_response(),
        None => error(
            StatusCode::NOT_FOUND,
            "Authorization is unavailable or expired",
        ),
    }
}

pub(super) async fn cancel(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let owner_id = match owner::principal(&state, &headers) {
        Ok(owner) => owner,
        Err(response) => return response,
    };
    match setup::cancel_setup(&state.codex_setup, &id, &owner_id).await {
        Some(flow) => Json(flow).into_response(),
        None => error(
            StatusCode::NOT_FOUND,
            "Authorization is unavailable or expired",
        ),
    }
}

pub(super) async fn models(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
) -> Response {
    if let Err(response) = owner::principal(&state, &headers) {
        return response;
    }
    let config = state.config.lock().clone();
    match setup::models_for_config(&config).await {
        Ok(models) => Json(models).into_response(),
        Err(_) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Unable to read Codex credential state",
        ),
    }
}

pub(super) async fn apply_model(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
    body: Result<Json<setup::ApplyModel>, JsonRejection>,
) -> Response {
    if let Err(response) = owner::principal(&state, &headers) {
        return response;
    }
    let Json(request) = match body {
        Ok(body) => body,
        Err(_) => return error(StatusCode::BAD_REQUEST, "Invalid model selection request"),
    };

    let _write = state.config_update_lock.lock().await;
    let current = state.config.lock().clone();
    match setup::is_connected(&current).await {
        Ok(true) => {}
        Ok(false) => return error(StatusCode::CONFLICT, "Connect your ChatGPT account first"),
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Unable to read Codex credential state",
            );
        }
    }
    let updated = match setup::model_update(&current, &request) {
        Ok(updated) => updated,
        Err(message) => return error(StatusCode::CONFLICT, message),
    };
    if updated.validate().is_err() {
        return error(
            StatusCode::BAD_REQUEST,
            "Configuration is invalid; fix it before applying a model",
        );
    }
    if updated.save().await.is_err() {
        return error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Unable to save configuration; selection was not changed",
        );
    }
    let selected = updated.default_model.clone();
    *state.config.lock() = updated;
    Json(json!({ "applied": true, "is_default": true, "selected_model": selected })).into_response()
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}
