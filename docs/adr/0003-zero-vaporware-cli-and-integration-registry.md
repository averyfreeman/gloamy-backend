# ADR-0003: Zero-Vaporware CLI & Integration Registry

**Status:** Accepted  
**Date:** 2026-12-03  

## Context
A brownfield audit revealed misleading "dead-end" CLI surfaces:
- `gloamy integrations` had only `info <name>` (no `list`) and advertised 32 `ComingSoon` placeholder entries (Spotify, Sonos, 8Sleep, etc.), while two implemented channels (`Nostr`, `Nextcloud Talk`) were mistakenly listed as `ComingSoon`.
- `gloamy channel add` and `gloamy channel remove` unconditionally called `anyhow::bail!`, telling users to run `gloamy onboard` or edit `config.toml` manually.

## Decision
1. **Zero-Vaporware Registry:** Remove `IntegrationStatus::ComingSoon` and all 30 unimplemented placeholder entries from `src/integrations/registry.rs`. Every entry in `registry.rs` MUST correspond to real implemented code.
2. **Discoverable CLI:** Add `gloamy integrations list [--category ...] [--status ...]` and make bare `gloamy integrations` default to `list`.
3. **No Dead-End Subcommands:** Remove `gloamy channel add` and `gloamy channel remove` rather than shipping `bail!`-only stubs. Retain `gloamy migrate openclaw` (verified working via unit tests).

## Consequences
- Every CLI subcommand and every listed integration in `gloamy` represents real, testable functionality.
- Future integrations must be implemented before being registered.
