# Owly Backend Release Process

This runbook describes the release flow implemented by `.github/workflows/release.yml`.

## Supported Targets

Every release publishes checksummed archives for all three supported host targets:
- `owly-x86_64-unknown-linux-gnu.tar.gz`
- `owly-aarch64-unknown-linux-gnu.tar.gz`
- `owly-aarch64-apple-darwin.tar.gz`
- `SHA256SUMS`

Each archive contains `owly`, `owlyd`, and `owly-cli` at archive root, matching
`owly-desktop/scripts/prepare-backend-sidecar.sh`.

## Release Procedure

1. Ensure `CI` (`.github/workflows/ci.yml`) is green on `main`.
2. Verify `Cargo.toml` (and workspace crate versions in `crates/*/Cargo.toml`) and `docs/openapi.json` are up to date for the target version `X.Y.Z`.
3. Tag and push `vX.Y.Z` (or run `Release` manually via `workflow_dispatch` with `version=X.Y.Z` and `channel=stable|beta`).
4. Confirm all three `build` jobs and the `publish` job succeed in GitHub Actions.
5. Verify release assets and checksums exist:
   ```bash
   gh release view vX.Y.Z -R averyfreeman/owly-backend --json assets -q '.assets[].name'
   ```
6. Update `owly-desktop/backend-version.txt` (if bumping version) and trigger `owly-desktop` release/packaging.

## Recovery

If a release job fails partway through (e.g., runner capacity), re-run the failed workflow
or re-dispatch `Release` with the same version; `publish` uses `gh release upload --clobber`
when the release tag already exists.
