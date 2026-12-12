# CI Workflow Map

This document summarizes the active GitHub Actions workflows in `owly-backend`.

## Workflows

### `.github/workflows/ci.yml` (`CI`) — Merge-Blocking
- **Triggers:** pushes to `main` and pull requests targeting `main`.
- **Jobs:**
  - `test` (`ubuntu-latest`, `macos-latest`): `cargo fmt --all -- --check` (Linux), `cargo test --workspace --locked`, and OpenAPI snapshot parity (`owlyd openapi` == `docs/openapi.json`).
  - `build`: release builds of `-p owly -p owlyd -p owly-cli` for:
    - `x86_64-unknown-linux-gnu` (`ubuntu-latest`)
    - `aarch64-unknown-linux-gnu` (`ubuntu-24.04-arm`)
    - `aarch64-apple-darwin` (`macos-latest`)

### `.github/workflows/release.yml` (`Release`) — Release Publishing
- **Triggers:** `v*` tag pushes and manual `workflow_dispatch` (`version`, `channel`).
- **Jobs:**
  - `validate`: enforces semver syntax and verifies `Cargo.toml` matches the release version.
  - `build`: builds `owly`, `owlyd`, and `owly-cli`, verifies `owlyd openapi` parity, and archives `owly-<target>.tar.gz` for all three supported targets.
  - `publish`: verifies all three target tarballs exist, generates `SHA256SUMS`, and creates/updates the GitHub Release via `gh release`.

### `.github/dependabot.yml` (Dependabot)
- Weekly grouped updates for `cargo`, `github-actions`, and `docker`.

## Maintenance Rules

- Keep builds deterministic (`--locked`) and aligned with the three supported PC-class targets in `AGENTS.md`.
- Keep `docs/openapi.json` synced whenever gateway routes or schemas change.
- Web UI (`owly-web`) and desktop (`owly-desktop`) CI/release workflows live in their own repositories.
