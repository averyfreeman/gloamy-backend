use super::{APP_SERVER_REQUEST_TIMEOUT, CodexAppServerClient};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitWindowSnapshot {
    pub used_percent: i32,
    pub remaining_percent: i32,
    pub window_duration_mins: Option<i64>,
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetCreditDetail {
    pub id: String,
    pub reset_type: String,
    pub status: String,
    pub granted_at: i64,
    pub expires_at: Option<i64>,
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetCreditsSummary {
    pub available_count: i64,
    pub credits: Vec<ResetCreditDetail>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountTokenUsageOverview {
    pub lifetime_tokens: Option<i64>,
    pub peak_daily_tokens: Option<i64>,
    pub longest_running_turn_sec: Option<i64>,
    pub current_streak_days: Option<i64>,
    pub longest_streak_days: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexUsageSnapshot {
    pub plan_type: Option<String>,
    pub ordinary_usage_allowed: Option<bool>,
    pub primary: Option<RateLimitWindowSnapshot>,
    pub secondary: Option<RateLimitWindowSnapshot>,
    pub has_credits: bool,
    pub unlimited_credits: bool,
    pub credits_balance: Option<String>,
    pub reset_credits: ResetCreditsSummary,
    pub token_usage: Option<AccountTokenUsageOverview>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetApplyOutcome {
    pub outcome: String,
    pub idempotency_key: String,
}

impl CodexAppServerClient {
    /// Read live Codex rate-limit windows, earned reset credits (with expiry metadata),
    /// and best-effort account token usage overview. Never returns `accountId` or credentials.
    pub async fn read_usage_and_resets(&mut self) -> Result<CodexUsageSnapshot> {
        let rate_limits = self
            .request(
                "account/rateLimits/read",
                json!({ "excludeResetCreditDetails": false }),
                APP_SERVER_REQUEST_TIMEOUT,
            )
            .await
            .context("Failed to read Codex account rate limits")?;

        let token_usage_raw = self
            .request("account/usage/read", json!({}), APP_SERVER_REQUEST_TIMEOUT)
            .await
            .ok();

        Ok(parse_usage_snapshot(&rate_limits, token_usage_raw.as_ref()))
    }

    /// Redeem an earned Codex rate-limit reset credit via `account/rateLimitResetCredit/consume`.
    pub async fn consume_reset_credit(
        &mut self,
        credit_id: Option<&str>,
        idempotency_key: &str,
    ) -> Result<ResetApplyOutcome> {
        let mut params = json!({ "idempotencyKey": idempotency_key });
        if let Some(id) = credit_id.map(str::trim).filter(|id| !id.is_empty()) {
            params["creditId"] = Value::String(id.to_owned());
        }
        let result = self
            .request(
                "account/rateLimitResetCredit/consume",
                params,
                APP_SERVER_REQUEST_TIMEOUT,
            )
            .await
            .context("Failed to consume Codex rate-limit reset credit")?;

        let outcome = result
            .get("outcome")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();

        Ok(ResetApplyOutcome {
            outcome,
            idempotency_key: idempotency_key.to_owned(),
        })
    }
}

pub(crate) fn parse_usage_snapshot(
    rate_limits_result: &Value,
    token_usage_result: Option<&Value>,
) -> CodexUsageSnapshot {
    let bucket = rate_limits_result.get("rateLimits");
    let credits_node = bucket.and_then(|b| b.get("credits"));

    let primary = bucket.and_then(|b| b.get("primary")).and_then(parse_window);
    let secondary = bucket
        .and_then(|b| b.get("secondary"))
        .and_then(parse_window);

    let reset_node = rate_limits_result.get("rateLimitResetCredits");
    let available_count = reset_node
        .and_then(|n| n.get("availableCount"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let credits = reset_node
        .and_then(|n| n.get("credits"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_reset_credit).collect())
        .unwrap_or_default();

    let token_usage =
        token_usage_result
            .and_then(|u| u.get("summary"))
            .map(|s| AccountTokenUsageOverview {
                lifetime_tokens: s.get("lifetimeTokens").and_then(Value::as_i64),
                peak_daily_tokens: s.get("peakDailyTokens").and_then(Value::as_i64),
                longest_running_turn_sec: s.get("longestRunningTurnSec").and_then(Value::as_i64),
                current_streak_days: s.get("currentStreakDays").and_then(Value::as_i64),
                longest_streak_days: s.get("longestStreakDays").and_then(Value::as_i64),
            });

    CodexUsageSnapshot {
        plan_type: bucket
            .and_then(|b| b.get("planType"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        ordinary_usage_allowed: rate_limits_result
            .get("ordinaryUsageAllowed")
            .and_then(Value::as_bool),
        primary,
        secondary,
        has_credits: credits_node
            .and_then(|c| c.get("hasCredits"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        unlimited_credits: credits_node
            .and_then(|c| c.get("unlimited"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        credits_balance: credits_node
            .and_then(|c| c.get("balance"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        reset_credits: ResetCreditsSummary {
            available_count,
            credits,
        },
        token_usage,
    }
}

fn parse_window(node: &Value) -> Option<RateLimitWindowSnapshot> {
    let used = node.get("usedPercent")?.as_i64()? as i32;
    let clamped_used = used.clamp(0, 100);
    Some(RateLimitWindowSnapshot {
        used_percent: clamped_used,
        remaining_percent: (100 - clamped_used).clamp(0, 100),
        window_duration_mins: node.get("windowDurationMins").and_then(Value::as_i64),
        resets_at: node.get("resetsAt").and_then(Value::as_i64),
    })
}

fn parse_reset_credit(node: &Value) -> Option<ResetCreditDetail> {
    Some(ResetCreditDetail {
        id: node.get("id")?.as_str()?.to_owned(),
        reset_type: node
            .get("resetType")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned(),
        status: node
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned(),
        granted_at: node.get("grantedAt").and_then(Value::as_i64).unwrap_or(0),
        expires_at: node.get("expiresAt").and_then(Value::as_i64),
        title: node
            .get("title")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        description: node
            .get("description")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_rate_limits_reset_credits_and_token_usage() {
        let rl = json!({
            "ordinaryUsageAllowed": true,
            "accountId": "secret-should-never-surface",
            "rateLimits": {
                "planType": "plus",
                "primary": { "usedPercent": 15, "windowDurationMins": 300, "resetsAt": 1797043280 },
                "secondary": { "usedPercent": 96, "windowDurationMins": 10080, "resetsAt": 1797052505 },
                "credits": { "hasCredits": false, "unlimited": false, "balance": "0" }
            },
            "rateLimitResetCredits": {
                "availableCount": 2,
                "credits": [
                    {
                        "id": "rc_1",
                        "resetType": "codexRateLimits",
                        "status": "available",
                        "grantedAt": 1794521416,
                        "expiresAt": 1797113416,
                        "title": "Full reset (Weekly + 5 hr)",
                        "description": "Free reset credit."
                    }
                ]
            }
        });
        let usage = json!({
            "summary": {
                "lifetimeTokens": 500000,
                "peakDailyTokens": 120000,
                "longestRunningTurnSec": 900,
                "currentStreakDays": 7,
                "longestStreakDays": 30
            }
        });

        let parsed = parse_usage_snapshot(&rl, Some(&usage));
        assert_eq!(parsed.plan_type.as_deref(), Some("plus"));
        assert_eq!(parsed.ordinary_usage_allowed, Some(true));
        assert_eq!(parsed.primary.as_ref().unwrap().remaining_percent, 85);
        assert_eq!(parsed.secondary.as_ref().unwrap().remaining_percent, 4);
        assert_eq!(parsed.reset_credits.available_count, 2);
        assert_eq!(parsed.reset_credits.credits.len(), 1);
        assert_eq!(parsed.reset_credits.credits[0].id, "rc_1");
        assert_eq!(parsed.reset_credits.credits[0].expires_at, Some(1797113416));
        assert_eq!(
            parsed.token_usage.as_ref().unwrap().lifetime_tokens,
            Some(500000)
        );
    }
}
