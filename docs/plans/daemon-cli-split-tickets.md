# Daemon / Remote CLI Split — Vertical-Slice Tickets (`bbq tickets`)

## Architecture Decision
Keep `gloamyd` (headless daemon) and `gloamy-cli` (thin remote API client) inside `gloamy-backend` as a Cargo workspace:
- `crates/gloamy-protocol` — shared HTTP/WS request/response DTOs & OpenAPI contract types
- `crates/gloamyd` — headless daemon (`gateway`, `daemon`, `channel`, `service`, `cron`, `memory`, `desktop-info`, `doctor`) + `contrib/init/{systemd,openrc,launchd,sysv}`
- `crates/gloamy-cli` — thin remote controller (`--url` / `~/.gloamy/client.toml`, `pair`, `agent`, `status`, `history`, `memory`, `cost`, `cron`, `config`) with zero SQLite/Axum/browser dependencies

---

### Task 1: Extract `crates/gloamy-protocol` shared DTOs
- **Scope:** Move Gateway HTTP/WS request/response structs and error envelopes into `crates/gloamy-protocol` so daemon and remote CLI share 1:1 typed contracts with `docs/openapi.json`.
- **Verification:** `cargo test -p gloamy-protocol`

### Task 2: Extract `crates/gloamyd` + `systemd` / `OpenRC` / `launchd` / `SysVinit` templates
- **Scope:**
  - Create `crates/gloamyd` binary owning Axum Gateway, SQLite memory, agent loop, channels, cron, and `service` management (`src/service/mod.rs` targeting `gloamyd`).
  - Ship checked-in init templates in `contrib/init/`:
    - `contrib/init/systemd/gloamyd.service` (user & system unit)
    - `contrib/init/openrc/gloamyd` (`openrc-run`)
    - `contrib/init/launchd/com.gloamy.daemon.plist`
    - `contrib/init/sysv/gloamyd` (LSB init script)
  - Update `gloamy-frontend-desktop/scripts/prepare-backend-sidecar.sh` & `manager.rs` to target `gloamyd` (with `gloamy` compatibility fallback).
- **Verification:** `cargo test -p gloamyd`, `gloamyd --version`, `gloamyd service install` unit tests.

### Task 3: Create `crates/gloamy-cli` thin remote API client
- **Scope:**
  - Create `crates/gloamy-cli` depending only on lightweight client crates (`clap`, `reqwest`, `tokio-tungstenite`, `serde`, `dialoguer`).
  - Support `~/.gloamy/client.toml` (`base_url`, `token`) and `--url` / `GLOAMY_URL` / `GLOAMY_TOKEN` overrides.
  - Implement `pair`, `agent` (WS `/ws/chat` + `POST /api/chat` fallback), `status`, `cost`, `history`, `memory`, `cron`, and `config` against `gloamyd`'s Gateway API without requiring a local daemon.
- **Verification:** `cargo build -p gloamy-cli` succeeds without `rusqlite`/`axum`/`chromiumoxide`; end-to-end `gloamy-cli status` and `gloamy-cli agent -m "hi"` against a running `gloamyd`.
