# ADR 0006: Reviewed domain skill profiles

**Status:** Accepted

## Context

Claude-Skills indexes 411 skills across 21 source domains. Some descriptions assume external tools, integrations, credentials or human review. Neither router can establish that a matching skill is appropriate for automatic use.

## Decision

Group the source domains into nine portable profiles with stable kebab-case IDs. Use qualified IDs from the original domains. Start with two reviewed pieces of inline guidance per source domain. Record the catalog commit, each source path and its content digest. Maintain a synthetic example for each profile. The separate Office Assistant profile was superseded by ADR-0007, which composes reviewed macOS app skills with all nine domain profiles.

The daemon ships the reviewed guidance in its catalog. It never imports or executes upstream scripts when selecting one of these profiles. Profile selection uses the existing authenticated local API and binds a revision to a new conversation. Resume only if that exact revision is available. Existing tool permissions and approvals govern actions. Shared employee profile grants remain a separate change.

## Validation

Validate coverage and source digests against the pinned Git commit. Run a synthetic prompt and a follow-up for each profile through the daemon and inspect the exact skill set delivered to the model. Model response quality and human review of additional skills remain separate acceptance checks.
