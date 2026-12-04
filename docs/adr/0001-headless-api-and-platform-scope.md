# ADR-0001: Headless API Boundary & Supported Platform Scope

**Status:** Accepted  
**Date:** 2026-12-03  

## Context
`gloamy-backend` originated as a fork containing an embedded web dashboard, multi-locale documentation trees (6 languages), legacy Python tooling, and broad hardware/OS aspirations (Windows, Android host, Intel macOS, microcontrollers). Maintaining all of those surfaces in one repository created severe documentation drift, broken build assumptions, and unmaintainable test scope.

## Decision
1. **Strict Headless Backend:** `gloamy-backend` is exclusively a Rust API server (`axum`), autonomous daemon, and CLI runtime. Legacy embedded UI serving remains disabled (`src/gateway/static_files.rs` returns `404`).
2. **4-Repo Ecosystem Contract:** All graphical frontends live in separate repositories and communicate strictly through the versioned OpenAPI 3.1 contract (`GET /api/openapi.json` + `docs/openapi.json`):
   - `gloamy-frontend-web` (Vue 3 SPA)
   - `gloamy-frontend-desktop` (Tauri 2 desktop host + sidecar)
   - `gloamy-mobile-client` (parallel native Kotlin + SwiftUI)
3. **Supported Host Targets:** Limited to PC-class `linux-amd64` (`x86_64-unknown-linux-gnu`), `linux-arm64` (`aarch64-unknown-linux-gnu`), and `aarch64-darwin` (`aarch64-apple-darwin`).
4. **English-Only Documentation:** Drop the inherited 6-locale documentation mandate. Maintain English-only docs (`README.md`, `docs/`, `docs/adr/`, `GLOSSARY.md`).

## Consequences
- Eliminates stale multi-locale parity obligations and dropped-platform confusion.
- Any API change in `gloamy-backend` must update `src/gateway/openapi.rs` and `docs/openapi.json`.
