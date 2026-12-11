# ADR-0008: Smart Prompt Triage, Reorderable Chaining, Hybrid SQLite Skill RAG, and Deterministic Work Product Ledger

## Status

Accepted

## Context

Owly targets non-technical employers and cross-functional teams who describe complex, multi-part business goals in plain language. Loading a multi-hundred-skill catalog into every model turn bloats prompt context (~47k–71k tokens of YAML alone), degrades instruction adherence, and invalidates provider KV prompt caches. Conversely, exposing raw role selectors, skill checkboxes, vector settings, and JSON contracts overwhelms everyday users.

Prototype evaluation against real-world, wide-scoped business prompts surfaced four essential requirements:

1. **Zero-Knob Automation by Default:** Role selection (`any`, defaulting to `operations-manager` when broad), skill/plugin retrieval, and multi-step separation must happen automatically, with technical details tucked behind an optional Developer Inspector and collapsed prompt-preview disclosures.
2. **Three-Tier Triage with Verbatim Partial Omission:**
   - **Tier 1 (`auto_run`):** Focused single-domain prompts execute immediately with zero staging friction.
   - **Tier 2 (`auto_split`):** Manageable 2–3 step prompts separate into dependency-ordered steps automatically.
   - **Tier 3 (`overload_trim_required`):** Overloaded prompts crossing conflicting audience boundaries (internal vs. external) or exceeding single-step capability budgets highlight **exact verbatim substrings** to set aside, offer one-click trimming or chained sequential execution, and preserve cut clauses as queued follow-up steps.
3. **Hybrid Embedded SQLite Skill Retrieval:** Store skill metadata, `sha256` digests, token budgets, `FTS5` lexical indexes, and Matryoshka (MRL) embeddings (`Qwen/Qwen3-Embedding-0.6B` truncated and L2-normalized to 512d via local `llama-server --embedding` or any OpenAI-compatible endpoint) directly in embedded SQLite (`rusqlite`), falling back cleanly to `FTS5` offline.
4. **Deterministic Work Product & Activity Ledger (`owly.work_product.v1`):** Upon completion of a task or multi-step chain, users need a single **Results** packet built strictly from observed runtime tool/file/schedule events (never LLM self-reporting) summarizing deliverables created, chronological actions completed, scheduled/deferred items, and open follow-ups.

## Decision

1. **Primary Skill Catalog & Contract:** Standardize external skill catalog indexing on pure-MIT `SKILL.md` collections (such as `alirezarezvani/claude-skills`) while enforcing structured CLI verification exit codes (`0=PASS`, `1=FIX`, `2=BLOCKED`), `"Clarify First"` guardrails, and `"Not this skill"` negative boundaries.
2. **Embedded SQLite Hybrid Catalog (`src/skills/catalog_index.rs`):** Index `SKILL.md` directories into `<workspace>/skills-catalog.db` using `FTS5` + `BLOB` exact cosine similarity (`crate::memory::vector`), supporting Matryoshka dimension truncation + L2 normalization in `OpenAiEmbedding`.
3. **Smart Triage & Chain Compiler (`src/skills/triage.rs`):**
   - Default `role_mode = "any"` with deterministic fallback to `operations-manager`.
   - Enforce verbatim byte-range verification (`&raw[start..end] == exact_text`) on all `omission_spans`.
   - Produce dependency-ordered, user-reorderable `owly.handoff.batch.v1` chains with strict internal vs. external audience isolation and mid-chain pause on blocking checks.
   - Strictly separate declarative marketplace `%plugins` from live stateful `MCP` servers.
4. **Deterministic Work Product Ledger (`owly.work_product.v1`):** Assemble run deliverables, activity changelog entries, scheduled items, and open flags from observed execution events.
5. **Frontend Experience (`owly-web`):** Ship **Guided Mode** (4-step flow: `Describe Goal` → `Plan & Order` → `Action Room` → `Results`) as the primary default on `/planner`, with **Expert Mode** (inline chat canvas) selectable via header toggle and full compiled prompt + attached capability previews available via collapsed disclosures and the Developer Inspector.

## Consequences

- Non-technical users can submit broad, multi-deliverable requests without learning prompt-engineering jargon or touching configuration knobs.
- Every step in a chain runs with a lean, pinned skill allowlist (under 10,000 skill tokens) and stable KV prefix cache.
- Audience separation prevents confidential internal financials from leaking into customer-facing marketing outputs.
- Zero external vector database daemons are required; local `llama-server --embedding` is optional and gracefully degrades to `FTS5`.
- Completed runs produce an auditable Work Product & Changelog grounded in observed runtime actions.
