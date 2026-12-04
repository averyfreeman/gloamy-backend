# AGENTS.md — Gloamy Backend Engineering Protocol

Scope: [`gloamy-backend`](https://github.com/averyfreeman/gloamy-backend) (Rust API server, autonomous daemon, and CLI).

---

## 1. Product Identity & Ecosystem Boundary

`gloamy-backend` is a **headless Rust API server, daemon, and CLI runtime**. It does **not** serve embedded UI assets (`src/gateway/static_files.rs` intentionally returns `404`).

### The 4-Repo Gloamy Ecosystem
- **`gloamy-backend`** (this repo): Rust `axum` gateway, agent loop, channels, tools, memory, CLI, and canonical OpenAPI 3.1 contract (`GET /api/openapi.json` + `docs/openapi.json`).
- **`gloamy-frontend-web`**: Standalone Vue 3 + TypeScript SPA.
- **`gloamy-frontend-desktop`**: Tauri 2 Rust desktop shell bundling `gloamy-frontend-web` (`ui` submodule) and the `gloamy` daemon sidecar.
- **`gloamy-mobile-client`**: Parallel native Android (Kotlin/Compose) and iOS (Swift/SwiftUI) monorepo consuming `docs/openapi.json`.

### Supported Platforms & Documentation Locale
- **Supported host targets:** Generic PC-class `linux-amd64` (`x86_64-unknown-linux-gnu`), `linux-arm64` (`aarch64-unknown-linux-gnu`), and `aarch64-darwin` (`aarch64-apple-darwin`) only. Do **not** add embedded boards, microcontrollers, firmware, Windows, Intel macOS, or Android-host support without a new ADR.
- **Documentation language:** **English only** (`README.md`, `docs/README.md`, `docs/adr/`, `GLOSSARY.md`). Do not add or maintain localized README/docs trees.

---

## 2. Architecture & Extension Contracts

Core subsystems are trait-driven and modular. Extend behavior by implementing traits and registering in factory modules:
- `src/providers/traits.rs` (`Provider`) — model I/O
- `src/channels/traits.rs` (`Channel`) — messaging transport
- `src/tools/traits.rs` (`Tool`) — sandboxed tool execution
- `src/memory/traits.rs` (`Memory`) — persistence & recall
- `src/observability/traits.rs` (`Observer`) — telemetry & cost tracking
- `src/runtime/traits.rs` (`RuntimeAdapter`) — execution runtime (`native`, `docker`, `wasm`)

### API & Streaming Contract
- **Machine-Readable Contract:** Any HTTP/WebSocket route or schema change MUST update `src/gateway/openapi.rs` and regenerate `docs/openapi.json` (`cargo run --quiet -- openapi > docs/openapi.json`).
- **Interactive Streaming:** `/ws/chat` is the single primary bidirectional chat/tool stream across web, desktop, CLI, and mobile clients.
- **Observability Streaming:** `/api/events` (SSE) is opt-in (`gateway.observability_sse`, `?observability=off` → `204`) and optionally forwards to `gateway.observability_sink_url`.
- **Auth Separation:** `gloamy auth` manages **upstream LLM provider credentials** (OAuth/API keys); `gloamy login` / `ask` / `logout` manages **remote Gloamy gateway sessions** (`POST /api/auth/login`, `~/.gloamy/session.json`).

---

## 3. Mandatory Engineering Rules

1. **Zero-Vaporware Rule (`ADR-0003`):**
   - Never register `ComingSoon` or unimplemented placeholder entries in `src/integrations/registry.rs`.
   - Never ship CLI subcommands that unconditionally `bail!`, print "edit config.toml instead", or lead nowhere.
2. **Anti-Monolith Ceiling:**
   - Do **not** create new source files exceeding ~500 lines.
   - When making substantive changes to existing legacy monoliths (`loop_.rs`, `schema.rs`, `channels/mod.rs`, `wizard.rs`, `gateway/mod.rs`), extract cohesive submodules rather than adding bulk.
3. **Lint & Dead-Code Discipline:**
   - Do **not** add new global `#![allow(...)]` suppressions in `src/lib.rs`. Burn down existing suppressions opportunistically.
4. **Secure by Default & Least Privilege:**
   - Deny-by-default on gateway/tool/shell boundaries. Never log secrets, raw tokens, or credentials.
   - Persist CLI session files (`~/.gloamy/session.json`) with `0600` permissions on Unix.
5. **Non-Interactive & Test Hygiene:**
   - Interactive terminal prompts (`dialoguer::Confirm` / `Select`) MUST respect `--ci` / `GLOAMY_CI=1` and MUST never block under `cfg!(test)`.
   - Never commit personal data, real credentials, or private URLs; use neutral `gloamy_*` placeholders in tests and docs.
6. **Architecture Decision Records & Glossary:**
   - Record significant architectural trade-offs in `docs/adr/000X-<slug>.md` and keep domain terminology current in `GLOSSARY.md`.

---

## 4. Golden Verification Command

Before committing or claiming work complete, run and pass:

```bash
cargo fmt --all -- --check
cargo test --lib --quiet
```

When modifying gateway routes, auth, or CLI remote commands, also run the live smoke check:

```bash
./scripts/api-smoke.sh
```

---

## 5. Git & Workflow Hygiene

- Use conventional commit titles (`feat(...)`, `fix(...)`, `chore(...)`, `docs(...)`, `refactor(...)`).
- Keep commits small, scoped, and easy to revert.
- Never silently drop failing tests or bypass verification without documenting why.
