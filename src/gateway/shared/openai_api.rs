//! Owner-only OpenAI API key configuration for a shared daemon.

use super::{SharedState, owner};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeyRequest {
    api_key: String,
}

pub(super) async fn get(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
) -> Response {
    if let Err(response) = owner::principal(&state, &headers) {
        return response;
    }
    let config = state.config.lock().clone();
    Json(super::super::openai_api::status(&config)).into_response()
}

pub(super) async fn put(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
    body: Result<Json<KeyRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = owner::principal(&state, &headers) {
        return response;
    }
    let request = match body {
        Ok(Json(request)) if !request.api_key.trim().is_empty() => request,
        _ => return error(StatusCode::BAD_REQUEST, "A non-empty API key is required"),
    };
    update(&state, Some(request.api_key)).await
}

pub(super) async fn delete(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
) -> Response {
    if let Err(response) = owner::principal(&state, &headers) {
        return response;
    }
    update(&state, None).await
}

pub(super) async fn verify(
    State(state): State<SharedState>,
    headers: axum::http::HeaderMap,
) -> Response {
    if let Err(response) = owner::principal(&state, &headers) {
        return response;
    }
    let config = state.config.lock().clone();
    Json(super::super::openai_api::verify(&config).await).into_response()
}

async fn update(state: &SharedState, api_key: Option<String>) -> Response {
    match super::super::openai_api::set_key(&state.config, &state.config_update_lock, api_key).await
    {
        Ok((status, _changed)) => Json(json!({
            "configured": status.configured,
            "source": status.source,
            "selected": status.selected,
            "stored": status.stored,
            "restart_required": false,
        }))
        .into_response(),
        Err(error) => {
            tracing::error!(%error, "failed to update shared OpenAI API credential");
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Unable to save OpenAI API credential",
            )
        }
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    error_response(status, message)
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}
