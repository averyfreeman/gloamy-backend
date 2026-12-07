# SOP Connectivity & Event Fan-In

This document describes the webhook and cron event sources available in the current runtime. The serialized MQTT trigger type remains readable for compatibility, but its listener is archived and cannot produce MQTT events. See [`deprecated/README.md`](../../deprecated/README.md) and the [archived IoT example](../../deprecated/mqtt-listener/docs/sop/cookbook-iot-alert-handler.md).

## Overview

Gloamy routes webhook and cron events through a unified SOP dispatcher (`dispatch_sop_event`).

Key behaviors:

- **Consistent trigger matching:** one matcher path for active event sources.
- **Run-start audit:** started runs are persisted via `SopAuditLogger`.
- **Headless safety:** in non-agent-loop contexts, `ExecuteStep` actions are logged as pending (not silently executed).

## Webhook Integration

### Endpoints

- **`POST /sop/{*rest}`**: SOP-only endpoint. Returns `404` if no SOP matches. No LLM fallback.
- **`POST /webhook`**: chat endpoint. It attempts SOP dispatch first; if no match, falls back to normal LLM flow.

Path matching is exact against configured webhook trigger path.

Example:

- Trigger path in SOP: `path = "/sop/deploy"`
- Matching request: `POST /sop/deploy`

### Authorization

When pairing is enabled (default), provide:

1. `Authorization: Bearer <token>` (from `POST /pair`)
2. Optional second layer: `X-Webhook-Secret: <secret>` when webhook secret is configured

### Idempotency

Use:

`X-Idempotency-Key: <unique-key>`

Defaults:

- TTL: 300s
- Duplicate response: `200 OK` with `"status": "duplicate"`

Idempotency keys are namespaced per endpoint (`/webhook` vs `/sop/*`).

### Example Request

```bash
curl -X POST http://127.0.0.1:3000/sop/deploy \
  -H "Authorization: Bearer <token>" \
  -H "X-Idempotency-Key: $(uuidgen)" \
  -H "Content-Type: application/json" \
  -d '{"message":"deploy-service-a"}'
```

Typical response:

```json
{
  "status": "accepted",
  "matched_sops": ["deploy-pipeline"],
  "source": "sop_webhook",
  "path": "/sop/deploy"
}
```

## Cron Integration

The scheduler evaluates cached cron triggers using a window-based check.

- **Window-based:** events within `(last_check, now]` are not missed.
- **At-most-once per expression per tick:** if multiple fire points are in one poll window, dispatch happens once.

Trigger example:

```toml
[[triggers]]
type = "cron"
expression = "0 0 8 * * *"
```

Cron expressions support 5, 6, or 7 fields.

## Security Defaults

| Feature | Mechanism |
|---|---|
| **Webhook auth** | Pairing bearer token (default required), optional shared secret header |
| **Rate limiting** | Per-client limits on webhook routes (`webhook_rate_limit_per_minute`, default `60`) |
| **Idempotency** | Header-based dedup (`X-Idempotency-Key`, default TTL `300s`) |
| **Cron validation** | Invalid cron expressions fail closed during parsing/cache build |

## Troubleshooting

| Symptom | Likely Cause | Fix |
|---|---|---|
| **Webhook** `401 Unauthorized` | missing bearer or invalid secret | re-pair token (`POST /pair`) and verify `X-Webhook-Secret` if configured |
| **`/sop/*` returns 404** | trigger path mismatch | ensure `SOP.toml` uses exact path (for example `/sop/deploy`) |
| **SOP started but step not executed** | headless trigger without active agent loop | run an agent loop for `ExecuteStep`, or design run to pause on approvals |
| **Cron not firing** | daemon not running or invalid expression | run `gloamy daemon`; check logs for cron parse warnings |
