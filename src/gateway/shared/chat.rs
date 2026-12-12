//! Employee-owned, text-only turns for the shared gateway.

use super::{SharedState, storage_error};
use crate::{
    agent::{TaskStatus, TaskStore, create_task_store, task_store::TaskSnapshot},
    config::Config,
    gateway::{
        ApiChatBody, GatewayRateLimiter, api, auth::extract_request_token, lanes::SessionLanes,
    },
    providers::{self, ChatMessage, ChatRequest, ProviderRuntimeOptions},
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use parking_lot::Mutex;
use serde_json::json;
use std::{path::PathBuf, time::Duration};
use uuid::Uuid;

const MAX_MESSAGES: usize = 100;

pub(super) struct SharedChat {
    config: std::sync::Arc<Mutex<Config>>,
    workspaces: PathBuf,
    lanes: SessionLanes,
    rate: GatewayRateLimiter,
}

impl SharedChat {
    pub fn new(config: std::sync::Arc<Mutex<Config>>, workspaces: PathBuf) -> Self {
        let snapshot = config.lock().clone();
        let rate = GatewayRateLimiter::new(
            snapshot.gateway.pair_rate_limit_per_minute,
            snapshot.gateway.webhook_rate_limit_per_minute,
            snapshot.gateway.rate_limit_max_keys,
        );
        Self {
            config,
            workspaces,
            lanes: SessionLanes::new(),
            rate,
        }
    }

    fn store(&self, employee: Uuid) -> anyhow::Result<Box<dyn TaskStore>> {
        create_task_store(&self.workspaces.join(employee.to_string()))
    }
}

fn employee(state: &SharedState, headers: &HeaderMap) -> Result<Uuid, Response> {
    let Some(token) = extract_request_token(headers) else {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "An employee session is required",
        ));
    };
    match state.sessions.inspect(token) {
        Ok(Some(session)) => Uuid::parse_str(&session.employee_id).map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid employee identity",
            )
        }),
        Ok(None) => Err(error(
            StatusCode::UNAUTHORIZED,
            "An employee session is required",
        )),
        Err(err) => Err(storage_error(err)),
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn missing_thread() -> Response {
    error(StatusCode::NOT_FOUND, "Session not found")
}

pub(super) async fn send(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(body): Json<ApiChatBody>,
) -> Result<Response, Response> {
    let employee_id = employee(&state, &headers)?;
    let message = body.message.trim();
    if message.is_empty() || message.len() > 32 * 1024 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Message must be between 1 and 32768 bytes",
        ));
    }
    let thread = match body.session_id.as_deref() {
        Some(id) => Uuid::parse_str(id).map_err(|_| missing_thread())?,
        None => Uuid::new_v4(),
    };
    let chat = &state.chat;
    let lane_key = format!("{employee_id}:{thread}");
    let Some(_turn) = chat.lanes.try_acquire(&lane_key) else {
        return Err(error(
            StatusCode::CONFLICT,
            "A turn is already running in this session",
        ));
    };
    let id = thread.to_string();
    let store = chat.store(employee_id).map_err(storage_error)?;
    let mut messages = if body.session_id.is_some() {
        store
            .load_by_thread_id(&id)
            .await
            .map_err(storage_error)?
            .ok_or_else(missing_thread)?
            .resumable_history
    } else {
        Vec::new()
    };
    if messages.len() >= MAX_MESSAGES {
        messages.drain(..messages.len() - (MAX_MESSAGES - 2));
    }

    let config = chat.config.lock().clone();
    let raw_provider = config.default_provider.as_deref().unwrap_or("openai");
    let provider_name = providers::canonical_provider_name(raw_provider);
    if !crate::config::provider_migration::is_supported_provider(raw_provider) {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "The host must configure OpenAI for shared chat",
        ));
    }
    let model = crate::model_catalog::require_model(provider_name, config.default_model.as_deref())
        .map_err(|_| {
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "The host must select a chat model",
            )
        })?;
    let reasoning_effort_override = match body.reasoning_effort.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            match providers::openai_codex::normalize_reasoning_effort(raw) {
                Some(norm) => Some(norm.to_string()),
                None => {
                    return Err(error(
                        StatusCode::BAD_REQUEST,
                        "reasoning_effort must be one of: low, medium, high, xhigh",
                    ));
                }
            }
        }
        _ => None,
    };
    let effective_effort = reasoning_effort_override
        .or_else(|| config.runtime.reasoning_effort.clone())
        .map(|effort| providers::openai_codex::clamp_reasoning_effort(&model, &effort));
    let provider: Box<dyn providers::Provider> = if provider_name == "openai" {
        let provider_api_key = config.api_key_for_provider(provider_name);
        providers::create_provider_with_url(
            provider_name,
            provider_api_key.as_deref(),
            config.api_url.as_deref(),
        )
    } else {
        providers::openai_codex::OpenAiCodexProvider::new(
            &ProviderRuntimeOptions {
                owly_dir: Some(crate::auth::state_dir_from_config(&config)),
                secrets_encrypt: config.secrets.encrypt,
                reasoning_enabled: config.runtime.reasoning_enabled,
                reasoning_effort: effective_effort,
                ..ProviderRuntimeOptions::default()
            },
            None,
        )
        .map(|provider| Box::new(provider) as Box<dyn providers::Provider>)
    }
    .map_err(|_| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "The host's model provider is unavailable",
        )
    })?;

    employee(&state, &headers)?;
    if !chat.rate.allow_webhook(&employee_id.to_string()) {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many chat requests for this employee",
        ));
    }
    messages.push(ChatMessage::user(message));
    let response = tokio::time::timeout(
        Duration::from_secs(120),
        provider.chat(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            &model,
            config.default_temperature,
        ),
    )
    .await
    .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "Model response timed out"))?
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Model request failed"))?
    .text
    .filter(|text| !text.trim().is_empty())
    .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Model did not return text"))?;
    employee(&state, &headers)?;
    messages.push(ChatMessage::assistant(&response));
    store
        .save_snapshot(TaskSnapshot {
            task_id: id.clone(),
            thread_id: id.clone(),
            channel: "shared-chat".into(),
            provider: provider_name.into(),
            model: model.clone(),
            status: TaskStatus::Completed,
            execution_history: messages.clone(),
            resumable_history: messages,
            latest_checkpoint_note: None,
            final_response: Some(response.clone()),
            last_error: None,
        })
        .await
        .map_err(storage_error)?;
    employee(&state, &headers)?;
    Ok(Json(json!({ "response": response, "model": model, "thread_id": id })).into_response())
}

pub(super) async fn history(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Response, Response> {
    let id = employee(&state, &headers)?;
    let records = state
        .chat
        .store(id)
        .map_err(storage_error)?
        .list_recent_tasks(50)
        .await
        .map_err(storage_error)?;
    employee(&state, &headers)?;
    Ok(Json(api::history_payload(records)).into_response())
}

pub(super) async fn thread(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(thread): Path<String>,
) -> Result<Response, Response> {
    let id = employee(&state, &headers)?;
    let thread = Uuid::parse_str(&thread).map_err(|_| missing_thread())?;
    let record = state
        .chat
        .store(id)
        .map_err(storage_error)?
        .load_by_thread_id(&thread.to_string())
        .await
        .map_err(storage_error)?
        .ok_or_else(missing_thread)?;
    employee(&state, &headers)?;
    Ok(Json(api::session_payload(record)).into_response())
}
