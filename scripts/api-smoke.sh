#!/usr/bin/env bash
set -euo pipefail

BASE_URL="${GLOAMY_URL:-http://127.0.0.1:42617}"
CODE="${GLOAMY_PAIRING_CODE:-}"

echo "[1/5] Checking /health..."
curl -fsS "$BASE_URL/health" | grep -q '"status"'

echo "[2/5] Fetching /api/openapi.json..."
curl -fsS "$BASE_URL/api/openapi.json" | grep -q '"openapi":"3.1.0"'

if [[ -n "$CODE" ]]; then
  echo "[3/5] Performing /api/auth/login handshake..."
  LOGIN_JSON="$(curl -fsS -X POST "$BASE_URL/api/auth/login" \
    -H "X-Pairing-Code: $CODE" \
    -H "Content-Type: application/json" \
    -d '{"client":"smoke-script","ttl_secs":3600}')"
  TOKEN="$(printf '%s' "$LOGIN_JSON" | python3 -c 'import sys,json; print(json.load(sys.stdin)["token"])')"
  AUTH_HEADER=(-H "Authorization: Bearer $TOKEN")
else
  echo "[3/5] Skipping /api/auth/login (set GLOAMY_PAIRING_CODE to test authenticated endpoints)"
  AUTH_HEADER=()
fi

if [[ ${#AUTH_HEADER[@]} -gt 0 ]]; then
  echo "[4/5] Checking /api/auth/session and /api/status..."
  curl -fsS "$BASE_URL/api/auth/session" "${AUTH_HEADER[@]}" | grep -q '"authenticated":true'
  curl -fsS "$BASE_URL/api/status" "${AUTH_HEADER[@]}" >/dev/null

  echo "[5/5] Testing /api/events?observability=off (expect 204) and /api/auth/logout..."
  CODE_204="$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL/api/events?observability=off" "${AUTH_HEADER[@]}")"
  [[ "$CODE_204" == "204" ]]
  curl -fsS -X POST "$BASE_URL/api/auth/logout" "${AUTH_HEADER[@]}" | grep -q '"logged_out":true'
fi

echo "API smoke checks passed."
