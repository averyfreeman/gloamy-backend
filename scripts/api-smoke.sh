#!/usr/bin/env bash
set -euo pipefail

BASE_URL="${GLOAMY_URL:-http://127.0.0.1:42617}"
CODE="${GLOAMY_PAIRING_CODE:-}"

echo "[1/6] Checking /health..."
curl -fsS "$BASE_URL/health" | grep -q '"status"'

echo "[2/6] Fetching /api/openapi.json..."
curl -fsS "$BASE_URL/api/openapi.json" | grep -q '"openapi":"3.1.0"'

if [[ -n "$CODE" ]]; then
  echo "[3/6] Performing /api/auth/login handshake..."
  LOGIN_JSON="$(curl -fsS -X POST "$BASE_URL/api/auth/login" \
    -H "X-Pairing-Code: $CODE" \
    -H "Content-Type: application/json" \
    -d '{"client":"smoke-script","ttl_secs":3600}')"
  TOKEN="$(printf '%s' "$LOGIN_JSON" | python3 -c 'import sys,json; print(json.load(sys.stdin)["token"])')"
  AUTH_HEADER=(-H "Authorization: Bearer $TOKEN")
else
  echo "[3/6] Skipping /api/auth/login (set GLOAMY_PAIRING_CODE to test authenticated endpoints)"
  AUTH_HEADER=()
fi

if [[ ${#AUTH_HEADER[@]} -gt 0 ]]; then
  echo "[4/6] Checking employee catalog access and owner separation..."
  curl -fsS "$BASE_URL/api/auth/session" "${AUTH_HEADER[@]}" | grep -q '"authenticated":true'
  curl -fsS "$BASE_URL/api/status" "${AUTH_HEADER[@]}" >/dev/null
  curl -fsS "$BASE_URL/api/integrations" "${AUTH_HEADER[@]}" |
    python3 -c 'import json,sys; ids={item["id"] for item in json.load(sys.stdin)["integrations"]}; assert ids == {"openai-api", "openai-codex"}, ids'
  OWNER_STATUS="$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL/api/auth/owner/session" "${AUTH_HEADER[@]}")"
  [[ "$OWNER_STATUS" == "401" ]]

  echo "[5/6] Testing /api/events?observability=off (expect 204) and /api/auth/logout..."
  CODE_204="$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL/api/events?observability=off" "${AUTH_HEADER[@]}")"
  [[ "$CODE_204" == "204" ]]
  curl -fsS -X POST "$BASE_URL/api/auth/logout" "${AUTH_HEADER[@]}" | grep -q '"logged_out":true'
fi

if [[ -n "${GLOAMY_DAEMON_CONFIG_DIR:-}" ]]; then
  echo "[6/6] Exercising host-owner code exchange and revocation..."
  DAEMON_BIN="${GLOAMYD_BIN:-gloamyd}"
  OWNER_CODE_OUTPUT="$("$DAEMON_BIN" --config-dir "$GLOAMY_DAEMON_CONFIG_DIR" owner-code)"
  OWNER_CODE="$(printf '%s' "$OWNER_CODE_OUTPUT" | python3 -c 'import re,sys; text=sys.stdin.read(); match=re.search(r"Owner code: ([0-9a-f]+)", text); assert match, "owner code missing"; print(match.group(1))')"
  OWNER_SESSION="$(curl -fsS -X POST "$BASE_URL/api/auth/owner/exchange" \
    -H "Content-Type: application/json" \
    -d "{\"code\":\"$OWNER_CODE\"}")"
  OWNER_TOKEN="$(printf '%s' "$OWNER_SESSION" | python3 -c 'import json,sys; print(json.load(sys.stdin)["access_token"])')"
  curl -fsS "$BASE_URL/api/auth/owner/session" -H "Authorization: Bearer $OWNER_TOKEN" |
    grep -q '"authenticated":true'
  curl -fsS "$BASE_URL/api/integrations/openai-api/credential" -H "Authorization: Bearer $OWNER_TOKEN" |
    python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["source"] in {"none", "config", "environment"}; assert isinstance(value["selected"], bool); assert isinstance(value["stored"], bool); assert "api_key" not in value'
  curl -fsS -X POST "$BASE_URL/api/integrations/openai-api/credential/verify" -H "Authorization: Bearer $OWNER_TOKEN" |
    python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["status"] == "not_configured", value; assert value["source"] == "none"; assert isinstance(value["selected"], bool); assert "api_key" not in value'
  curl -fsS -X POST "$BASE_URL/api/auth/owner/logout" -H "Authorization: Bearer $OWNER_TOKEN" |
    grep -q '"logged_out":true'
else
  echo "[6/6] Skipping host-owner code exchange (set GLOAMY_DAEMON_CONFIG_DIR for a shared daemon)"
fi

echo "API smoke checks passed."
