# ADR-0002: CLI Remote Session Auth vs. Upstream Provider Auth

**Status:** Accepted  
**Date:** 2026-12-03  

## Context
Headless usage via `curl`, CLI scripts, web browsers, and mobile apps requires an ergonomic login handshake so clients do not have to pass raw pairing codes or repeat `--url`/`--token` boilerplate on every command. At the same time, `gloamy` already has a `gloamy auth` subcommand family for upstream LLM provider OAuth (e.g., OpenAI Codex).

## Decision
1. **Dedicated Gateway Session Handshake:**
   - `POST /api/auth/login` exchanges `X-Pairing-Code` or `Authorization: Bearer` (or trusted loopback UI origin) for a bounded, revocable session token + `HttpOnly; SameSite=Lax` `gloamy_session` cookie (default TTL: 24h for CLI/web, 30d for `mobile*` clients).
   - `GET /api/auth/session` inspects active session metadata; `POST /api/auth/logout` revokes it.
   - `/ws/chat`, `/api/events`, and `/api/*` accept `Authorization: Bearer`, `Cookie: gloamy_session=...`, or `?token=` (for WebSocket).
2. **Zero-Boilerplate Top-Level CLI Commands:**
   - Keep `gloamy login`, `gloamy ask <prompt...>`, and `gloamy logout` at top-level, storing session state in `~/.gloamy/session.json` (`0600`).
   - Keep `gloamy auth` exclusively for **upstream LLM provider credentials** and reflect that distinction explicitly in CLI help text.
3. **Streaming Split:**
   - Standardize `/ws/chat` as the single primary real-time chat/tool stream.
   - Keep `/api/events` (SSE) opt-in (`gateway.observability_sse`, `?observability=off` → `204`) with optional forwarding to `gateway.observability_sink_url`.

## Consequences
- Minimal keystrokes for daily CLI usage (`gloamy login` once, then `gloamy ask ...`).
- Mobile clients reuse the exact same `POST /api/auth/login` endpoint with a 30-day device session stored in Keystore/Keychain over HTTPS/WSS.
