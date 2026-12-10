# ADR-0003: Zero-Vaporware CLI & Integration Registry

**Status:** Accepted  
**Date:** 2026-12-03  

## Context
A brownfield audit revealed misleading "dead-end" CLI surfaces:
- `owly integrations` had only `info <name>` (no `list`) and advertised 32 `ComingSoon` placeholder entries (Spotify, Sonos, 8Sleep, etc.), while two implemented channels (`Nostr`, `Nextcloud Talk`) were mistakenly listed as `ComingSoon`.
- `owly channel add` and `owly channel remove` unconditionally called `anyhow::bail!`, telling users to run `owly onboard` or edit `config.toml` manually.

## Decision
1. **Zero-Vaporware Registry:** Remove `IntegrationStatus::ComingSoon` and all 30 unimplemented placeholder entries from `src/integrations/registry.rs`. Every entry in `registry.rs` MUST correspond to real implemented code.
2. **Discoverable CLI:** Add `owly integrations list [--category ...] [--status ...]` and make bare `owly integrations` default to `list`.
3. **No Dead-End Subcommands:** Remove `owly channel add` and `owly channel remove` rather than shipping `bail!`-only stubs. Retain `owly migrate openclaw` (verified working via unit tests).

## Consequences
- Every CLI subcommand and every listed integration in `owly` represents real, testable functionality.
- Future integrations must be implemented before being registered.
