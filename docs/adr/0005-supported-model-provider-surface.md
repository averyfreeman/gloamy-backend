# ADR-0005: Supported inference provider surface

**Status:** Accepted (Updated for v0.5.0)  
**Date:** 2026-12-10

## Context

Owly inherited a large catalog of 27 model providers and aliases. Carrying unmaintained provider implementations increases compile times, test bloat, and startup drift. At the same time, limiting the daemon exclusively to OpenAI blocks Anthropic, Google Gemini, and local/custom OpenAI-compatible inference servers (Ollama, vLLM, LM Studio).

## Decision

1. `owlyd gateway` and `owlyd daemon` support five canonical **Inference Providers**:
   - `openai` (OpenAI API key)
   - `openai-codex` (ChatGPT OAuth device-code login, including `codex` alias)
   - `anthropic` (Anthropic Claude API)
   - `gemini` (Google Gemini API, including `google` / `google-gemini` aliases)
   - `compatible` (custom OpenAI-compatible or Anthropic-compatible endpoints via `custom:<URL>` / `anthropic-custom:<URL>`)
2. Unmaintained provider modules (`bedrock`, `copilot`, `glm`, `ollama`, `openrouter`, `telnyx`) are removed. Local servers such as Ollama and vLLM use the `compatible` provider.
3. Startup refuses an unsupported default provider and directs the operator to `owlyd migrate-provider --to openai|openai-codex`.
4. Inference provider endpoints live under `/api/providers/*` (replacing the overloaded `/api/integrations/*` namespace).

## Consequences

- `owlyd` supports the five approved inference providers cleanly with zero dead provider modules.
- Providers are cleanly separated from Messaging Channels (`/api/channels`), Host Capabilities (`/api/host/capabilities`), Plugins (`/api/plugins/*`), and MCP Servers (`/api/mcp/*`).
