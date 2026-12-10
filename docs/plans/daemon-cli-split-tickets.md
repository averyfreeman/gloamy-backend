# Daemon / Remote CLI Split — Vertical-Slice Tickets (`bbq tickets`)

## Architecture Decision
Keep `owlyd` (headless daemon) and `owly-cli` (thin remote API client) inside `owly-backend` as a Cargo workspace:
- `crates/owly-protocol` — shared HTTP/WS request/response DTOs & OpenAPI contract types
- `crates/owlyd` — headless daemon (`gateway`, `daemon`, `channel`, `service`, `cron`, `memory`, `desktop-info`, `doctor`) + `contrib/init/{systemd,openrc,launchd,sysv}`
- `crates/owly-cli` — thin remote controller (`--url` / `~/.owly/client.toml`, `pair`, `agent`, `status`, `history`, `memory`, `cost`, `cron`, `config`) with zero SQLite/Axum/browser dependencies

---

### Task 1: Extract `crates/owly-protocol` shared DTOs
- **Scope:** Move Gateway HTTP/WS request/response structs and error envelopes into `crates/owly-protocol` so daemon and remote CLI share 1:1 typed contracts with `docs/openapi.json`.
- **Verification:** `cargo test -p owly-protocol`

### Task 2: Extract `crates/owlyd` + `systemd` / `OpenRC` / `launchd` / `SysVinit` templates
- **Scope:**
  - Create `crates/owlyd` binary owning Axum Gateway, SQLite memory, agent loop, channels, cron, and `service` management (`src/service/mod.rs` targeting `owlyd`).
  - Ship checked-in init templates in `contrib/init/`:
    - `contrib/init/systemd/owlyd.service` (user & system unit)
    - `contrib/init/openrc/owlyd` (`openrc-run`)
    - `contrib/init/launchd/com.owly.daemon.plist`
    - `contrib/init/sysv/owlyd` (LSB init script)
  - Update `owly-frontend-desktop/scripts/prepare-backend-sidecar.sh` & `manager.rs` to target `owlyd` (with `owly` compatibility fallback).
- **Verification:** `cargo test -p owlyd`, `owlyd --version`, `owlyd service install` unit tests.

### Task 3: Create `crates/owly-cli` thin remote API client
- **Scope:**
  - Create `crates/owly-cli` depending only on lightweight client crates (`clap`, `reqwest`, `tokio-tungstenite`, `serde`, `dialoguer`).
  - Support `~/.owly/client.toml` (`base_url`, `token`) and `--url` / `OWLY_URL` / `OWLY_TOKEN` overrides.
  - Implement `pair`, `agent` (WS `/ws/chat` + `POST /api/chat` fallback), `status`, `cost`, `history`, `memory`, `cron`, and `config` against `owlyd`'s Gateway API without requiring a local daemon.
- **Verification:** `cargo build -p owly-cli` succeeds without `rusqlite`/`axum`/`chromiumoxide`; end-to-end `owly-cli status` and `owly-cli agent -m "hi"` against a running `owlyd`.
