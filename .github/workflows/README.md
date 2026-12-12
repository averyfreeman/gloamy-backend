# Workflow Directory

GitHub Actions loads runnable workflows from `.github/workflows/*.yml`.

## Active Workflows

- `.github/workflows/ci.yml` (`CI`)
  - Runs on pushes and pull requests to `main`.
  - Checks `cargo fmt --all -- --check`, `cargo test --workspace --locked`, OpenAPI parity (`owlyd openapi` vs `docs/openapi.json`), and release builds for all three supported targets (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`).
- `.github/workflows/release.yml` (`Release`)
  - Runs on `v*` tag pushes and manual `workflow_dispatch`.
  - Validates semver tag/input against `Cargo.toml`, builds `owly`, `owlyd`, and `owly-cli` for all three supported targets, verifies OpenAPI parity, packages `owly-<target>.tar.gz` + `SHA256SUMS`, and publishes the GitHub Release consumed by `owly-desktop`.

See [`docs/ci-map.md`](../../docs/ci-map.md) and [`docs/release-process.md`](../../docs/release-process.md) for operational details.
