//! Gateway endpoints for Codex subscription usage, reset credits, and agent auto-apply reset policy.

use super::AppState;
use crate::codex_app_server::{CodexAppServerClient, CodexUsageSnapshot};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const POLICY_FILENAME: &str = "codex_reset_policy.json";
const DEFAULT_THRESHOLD_PERCENT: u8 = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexResetPolicy {
    pub allow_agent_auto_apply_reset: bool,
    /// Remaining-quota percentage threshold at or below which an agent may auto-apply a reset credit.
    /// Explicitly supports values below 10% (valid range: 1..=100).
    pub auto_apply_remaining_threshold_percent: u8,
}

impl Default for CodexResetPolicy {
    fn default() -> Self {
        Self {
            allow_agent_auto_apply_reset: false,
            auto_apply_remaining_threshold_percent: DEFAULT_THRESHOLD_PERCENT,
        }
    }
}

#[derive(Serialize)]
struct CodexUsageResponse {
    connected: bool,
    app_server_installed: bool,
    usage: Option<CodexUsageSnapshot>,
    reset_policy: CodexResetPolicy,
    auto_apply_eligible: bool,
    warning: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateResetPolicyRequest {
    allow_agent_auto_apply_reset: bool,
    auto_apply_remaining_threshold_percent: u8,
}

#[derive(Deserialize, Default)]
pub(super) struct ApplyResetRequest {
    #[serde(default)]
    credit_id: Option<String>,
    #[serde(default)]
    idempotency_key: Option<String>,
}

#[derive(Serialize)]
struct ApplyResetResponse {
    outcome: String,
    idempotency_key: String,
    usage: Option<CodexUsageSnapshot>,
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

fn authorize(state: &AppState, headers: &HeaderMap, peer_addr: SocketAddr) -> Result<(), Response> {
    let valid_bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| state.pairing.is_valid_bearer_token(token));

    if valid_bearer || super::is_local_ui_request(peer_addr, headers) {
        return Ok(());
    }
    Err(error(
        StatusCode::UNAUTHORIZED,
        "A valid paired bearer token is required",
    ))
}

fn policy_path_from_config(config: &crate::config::Config) -> PathBuf {
    crate::auth::state_dir_from_config(config).join(POLICY_FILENAME)
}

pub(crate) fn load_reset_policy(path: &Path) -> CodexResetPolicy {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return CodexResetPolicy::default();
    };
    let Ok(mut parsed) = serde_json::from_str::<CodexResetPolicy>(&raw) else {
        return CodexResetPolicy::default();
    };
    parsed.auto_apply_remaining_threshold_percent =
        parsed.auto_apply_remaining_threshold_percent.clamp(1, 100);
    parsed
}

pub(crate) fn save_reset_policy(path: &Path, policy: &CodexResetPolicy) -> anyhow::Result<()> {
    if !(1..=100).contains(&policy.auto_apply_remaining_threshold_percent) {
        anyhow::bail!("auto_apply_remaining_threshold_percent must be between 1 and 100");
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(policy)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Evaluate whether an agent is currently allowed and eligible to auto-apply a reset credit.
pub(crate) fn evaluate_auto_apply_eligible(
    usage: &CodexUsageSnapshot,
    policy: &CodexResetPolicy,
) -> bool {
    if !policy.allow_agent_auto_apply_reset || usage.reset_credits.available_count <= 0 {
        return false;
    }
    let threshold = i32::from(policy.auto_apply_remaining_threshold_percent);
    let primary_low = usage
        .primary
        .as_ref()
        .is_some_and(|w| w.remaining_percent <= threshold);
    let secondary_low = usage
        .secondary
        .as_ref()
        .is_some_and(|w| w.remaining_percent <= threshold);
    primary_low || secondary_low
}

pub(super) async fn get_usage(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = authorize(&state, &headers, peer_addr) {
        return resp;
    }
    let config = state.config.lock().clone();
    let policy = load_reset_policy(&policy_path_from_config(&config));
    let connected = super::codex::is_connected(&config).await.unwrap_or(false);
    let app_server_installed = CodexAppServerClient::is_installed();

    if !app_server_installed {
        return Json(CodexUsageResponse {
            connected,
            app_server_installed: false,
            usage: None,
            reset_policy: policy,
            auto_apply_eligible: false,
            warning: Some(
                "Codex CLI is not installed on PATH; live usage and reset credits require Codex App Server."
                    .to_owned(),
            ),
        })
        .into_response();
    }

    match fetch_live_usage().await {
        Ok(snapshot) => {
            let eligible = evaluate_auto_apply_eligible(&snapshot, &policy);
            Json(CodexUsageResponse {
                connected: true,
                app_server_installed: true,
                usage: Some(snapshot),
                reset_policy: policy,
                auto_apply_eligible: eligible,
                warning: None,
            })
            .into_response()
        }
        Err(err) => Json(CodexUsageResponse {
            connected,
            app_server_installed: true,
            usage: None,
            reset_policy: policy,
            auto_apply_eligible: false,
            warning: Some(format!("Unable to load Codex usage snapshot: {err}")),
        })
        .into_response(),
    }
}

pub(super) async fn update_reset_policy(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<UpdateResetPolicyRequest>,
) -> Response {
    if let Err(resp) = authorize(&state, &headers, peer_addr) {
        return resp;
    }
    if !(1..=100).contains(&body.auto_apply_remaining_threshold_percent) {
        return error(
            StatusCode::BAD_REQUEST,
            "Threshold must be between 1% and 100% remaining quota.",
        );
    }
    let config = state.config.lock().clone();
    let policy = CodexResetPolicy {
        allow_agent_auto_apply_reset: body.allow_agent_auto_apply_reset,
        auto_apply_remaining_threshold_percent: body.auto_apply_remaining_threshold_percent,
    };
    let path = policy_path_from_config(&config);
    if let Err(err) = save_reset_policy(&path, &policy) {
        return error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Failed to save reset policy: {err}"),
        );
    }
    Json(policy).into_response()
}

pub(super) async fn apply_reset(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ApplyResetRequest>,
) -> Response {
    if let Err(resp) = authorize(&state, &headers, peer_addr) {
        return resp;
    }
    if !CodexAppServerClient::is_installed() {
        return error(
            StatusCode::BAD_GATEWAY,
            "Codex CLI is not installed on PATH; cannot apply reset credit.",
        );
    }

    let idempotency_key = body
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let mut client = match CodexAppServerClient::connect().await {
        Ok(client) => client,
        Err(err) => {
            return error(
                StatusCode::BAD_GATEWAY,
                &format!("Could not connect to Codex App Server: {err}"),
            );
        }
    };

    let outcome = match client
        .consume_reset_credit(body.credit_id.as_deref(), &idempotency_key)
        .await
    {
        Ok(res) => res,
        Err(err) => {
            return error(
                StatusCode::BAD_GATEWAY,
                &format!("Reset credit redemption failed: {err}"),
            );
        }
    };

    let refreshed = client.read_usage_and_resets().await.ok();
    Json(ApplyResetResponse {
        outcome: outcome.outcome,
        idempotency_key: outcome.idempotency_key,
        usage: refreshed,
    })
    .into_response()
}

async fn fetch_live_usage() -> anyhow::Result<CodexUsageSnapshot> {
    let mut client = CodexAppServerClient::connect().await?;
    client.read_usage_and_resets().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex_app_server::{RateLimitWindowSnapshot, ResetCreditsSummary};

    #[test]
    fn reset_policy_persists_sub_10_percent_thresholds_and_rejects_out_of_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("codex_reset_policy.json");

        let sub_ten = CodexResetPolicy {
            allow_agent_auto_apply_reset: true,
            auto_apply_remaining_threshold_percent: 2,
        };
        save_reset_policy(&path, &sub_ten).unwrap();
        let loaded = load_reset_policy(&path);
        assert_eq!(loaded, sub_ten);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let zero = CodexResetPolicy {
            allow_agent_auto_apply_reset: true,
            auto_apply_remaining_threshold_percent: 0,
        };
        assert!(save_reset_policy(&path, &zero).is_err());

        let over = CodexResetPolicy {
            allow_agent_auto_apply_reset: true,
            auto_apply_remaining_threshold_percent: 101,
        };
        assert!(save_reset_policy(&path, &over).is_err());
    }

    #[test]
    fn auto_apply_eligibility_respects_opt_in_credits_and_sub_10_threshold() {
        let snapshot = CodexUsageSnapshot {
            primary: Some(RateLimitWindowSnapshot {
                used_percent: 20,
                remaining_percent: 80,
                window_duration_mins: Some(300),
                resets_at: None,
            }),
            secondary: Some(RateLimitWindowSnapshot {
                used_percent: 97,
                remaining_percent: 3,
                window_duration_mins: Some(10080),
                resets_at: None,
            }),
            reset_credits: ResetCreditsSummary {
                available_count: 2,
                credits: Vec::new(),
            },
            ..Default::default()
        };

        // Disabled by default -> not eligible
        assert!(!evaluate_auto_apply_eligible(
            &snapshot,
            &CodexResetPolicy::default()
        ));

        // Enabled with 2% threshold while 3% remains -> not yet eligible
        assert!(!evaluate_auto_apply_eligible(
            &snapshot,
            &CodexResetPolicy {
                allow_agent_auto_apply_reset: true,
                auto_apply_remaining_threshold_percent: 2,
            }
        ));

        // Enabled with 5% threshold while 3% remains -> eligible!
        assert!(evaluate_auto_apply_eligible(
            &snapshot,
            &CodexResetPolicy {
                allow_agent_auto_apply_reset: true,
                auto_apply_remaining_threshold_percent: 5,
            }
        ));
    }
}
