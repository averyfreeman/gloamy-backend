# Gloamy Backend — Reference OpenAPI Specification (`docs/openapi.json`)

- **Baseline Spec:** [`docs/openapi.json`](./openapi.json) (OpenAPI `3.1.0`, API v`0.2.2`)
- **Coverage:** 19 paths / 22 operations
- **Regenerate Spec:** `gloamy openapi > docs/openapi.json`

## Architecture & Consumer Parity Diagram

Solid arrows (`-->`) denote implemented endpoints/consumers; dashed arrows (`-.->`) denote planned or unimplemented consumers.

```mermaid
flowchart LR
    D["gloamy-backend Daemon\n(Axum Gateway :42617)"]
    EP_AUTH["Auth & Pairing\n/pair, /api/auth/*"]
    EP_CHAT["Chat & Stream\n/api/chat, /ws/chat, /api/history, /api/session/&#123;id&#125;"]
    EP_OBS["Status, Cost & Events\n/health, /api/status, /api/cost*, /api/events"]
    EP_CFG["Config, Memory & Cron\n/api/config, /api/memory*, /api/cron*"]
    EP_SPEC["Schema Discovery\n/api/openapi.json"]

    W["gloamy-frontend-web\n(Vue 3 SPA)"]
    DT["gloamy-frontend-desktop\n(Tauri 2 + 4 IPC cmds)"]
    M["gloamy-mobile-client\n(Android + iOS)"]
    CLI["gloamy-cli\n(Planned Remote Client)"]

    D --> EP_AUTH
    D --> EP_CHAT
    D --> EP_OBS
    D --> EP_CFG
    D --> EP_SPEC

    EP_AUTH -->|"/pair"| W
    EP_AUTH -.->|"/api/auth/* missing"| W
    EP_CHAT -->|"/api/chat, /api/history, /api/session"| W
    EP_CHAT -.->|"/ws/chat missing"| W
    EP_OBS --> W
    EP_CFG --> W
    EP_SPEC -.->|"missing"| W

    EP_AUTH --> DT
    EP_CHAT --> DT
    EP_OBS --> DT
    EP_CFG --> DT

    EP_AUTH -.->|"M1 planned"| M
    EP_CHAT -.->|"M2-M3 planned"| M
    EP_OBS -.->|"M4 planned"| M
    EP_CFG -.->|"M5 planned"| M

    EP_AUTH -.->|"planned"| CLI
    EP_CHAT -.->|"planned"| CLI
    EP_OBS -.->|"planned"| CLI
    EP_CFG -.->|"planned"| CLI
```

## Endpoint Parity Matrix

| Endpoint | Summary | Web UI | Desktop UI | Mobile (Android/iOS) | Remote CLI (`gloamy-cli`) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `POST /api/auth/login` | Handshake login via X-Pairing-Code or Bearer token; returns scoped session token and Set-Cookie | missing | missing | planned (M1) | planned (`gloamy-cli`) |
| `POST /api/auth/logout` | Revoke active session token and clear session cookie | missing | missing | planned (M1) | planned (`gloamy-cli`) |
| `GET /api/auth/session` | Inspect current authenticated session | missing | missing | planned (M1) | planned (`gloamy-cli`) |
| `POST /api/chat` | Send a single-turn chat prompt to the agent | implemented | via embedded web UI | planned (M2) | planned (`gloamy-cli`) |
| `GET /api/config` | Get sanitized runtime config | implemented | via embedded web UI | planned (M5) | planned (`gloamy-cli`) |
| `PUT /api/config` | Update runtime config | implemented | via embedded web UI | planned (M5) | planned (`gloamy-cli`) |
| `GET /api/cost` | Usage & cost summary | implemented | via embedded web UI | planned (M4) | planned (`gloamy-cli`) |
| `GET /api/cost/timeline` | Cost timeline series | implemented | via embedded web UI | planned (M4) | planned (`gloamy-cli`) |
| `GET /api/cron` | List scheduled jobs | implemented | via embedded web UI | planned (M5) | planned (`gloamy-cli`) |
| `POST /api/cron` | Create a scheduled job | implemented | via embedded web UI | planned (M5) | planned (`gloamy-cli`) |
| `DELETE /api/cron/{id}` | Delete a scheduled job | implemented | via embedded web UI | planned (M5) | planned (`gloamy-cli`) |
| `GET /api/events` | Opt-in SSE observability stream (pass ?observability=off to suppress) | implemented | via embedded web UI | planned (M2-diag) | planned (`gloamy-cli`) |
| `GET /api/history` | List recent conversation threads | implemented | via embedded web UI | planned (M3) | planned (`gloamy-cli`) |
| `GET /api/memory` | List memory entries | implemented | via embedded web UI | planned (M4) | planned (`gloamy-cli`) |
| `POST /api/memory` | Store a memory entry | implemented | via embedded web UI | planned (M4) | planned (`gloamy-cli`) |
| `DELETE /api/memory/{key}` | Delete a memory entry by key | implemented | via embedded web UI | planned (M4) | planned (`gloamy-cli`) |
| `GET /api/openapi.json` | OpenAPI 3.1 specification document | missing | missing | planned (tooling) | planned (`gloamy-cli`) |
| `GET /api/session/{thread_id}` | Fetch messages for a specific thread | implemented | via embedded web UI | planned (M3) | planned (`gloamy-cli`) |
| `GET /api/status` | Runtime & provider status | implemented | via embedded web UI | planned (M4) | planned (`gloamy-cli`) |
| `GET /health` | Liveness & pairing status | implemented | via embedded web UI | planned (M1) | planned (`gloamy-cli`) |
| `POST /pair` | Exchange one-time 6-digit pairing code for a persistent bearer token | implemented | via embedded web UI | planned (M1) | planned (`gloamy-cli`) |
| `GET /ws/chat` | WebSocket bidirectional chat stream (auth via ?token=, Bearer header, or session cookie) | missing | missing | planned (M2) | planned (`gloamy-cli`) |
