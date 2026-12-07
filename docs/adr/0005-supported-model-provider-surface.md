# ADR-0005: Supported model provider surface for the daemon release

**Status:** Accepted  
**Date:** 2026-12-06

## Context

The current daemon release is an office assistant gateway with two approved OpenAI authentication choices: a standard OpenAI API key and ChatGPT sign-in. The inherited provider catalog is much broader. Starting against an unsupported provider can leave the daemon apparently healthy while office chat cannot use its configured model. Rewriting such a config during startup would also risk losing provider credentials or settings.

## Decision

1. `gloamyd gateway` and `gloamyd daemon` accept `openai` and `openai-codex` (including documented aliases) as the selected default provider. Codex App Server orchestration is deferred.
2. Startup refuses an unsupported default provider and names the local `gloamyd migrate-provider --to openai|openai-codex` recovery command. Startup does not modify the config.
3. The migration command first prints a redacted change summary. It writes only after an interactive yes or an explicit `--yes`, creates a unique recoverable config backup, and aborts if the file changed after preview.
4. Migration changes the default provider, clears the provider-specific default model and previous provider endpoint, and removes the generic credential only when it belongs to an unsupported provider. The separate OpenAI API key and unrelated TOML settings remain. The original credential remains in the backup.

## Consequences

- The selected/default model provider is bounded to the two approved authentication flows, while complete removal of provider modules and stale references remains a separate compatibility and archive task.
- A host operator must run the migration command on the daemon host before gateway startup when an older config selects another provider.
- Web and desktop clients cannot migrate an offline daemon in this slice; the host maintenance command is the recovery path until a trusted local launcher operation is available.
