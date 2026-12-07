# Gloamy Gateway OpenAPI contract

`src/gateway/openapi.rs` builds the canonical OpenAPI 3.1 document. The local daemon publishes the same document at `GET /api/openapi.json`. The shared gateway projects employee enrollment and text-chat operations alongside a distinct host-owner settings surface. Employee sessions scope chat and history to the paired employee; provider setup and model selection require a short-lived owner token exchanged from a one-time code issued over the local Unix control socket.

```sh
cargo run --locked -p gloamyd -- openapi > docs/openapi.json
cargo test --locked --lib gateway::openapi --quiet
```

The checked-in snapshot covers the canonical HTTP method and path pairs. Stable operation IDs identify operations in client bindings and the parity matrix. The route contract test compares explicit Axum declarations against the generated method/path inventory, including multi-method registrations. Root catch-all responses and the private Unix owner-control socket are outside the published HTTP contract. Shared mode publishes a filtered projection from the same specification.

## Client parity

| Surface | Thin CLI | Web and desktop UI | Shared gateway |
| --- | --- | --- | --- |
| Health and authentication | Bounded login, status and logout. Legacy pairing remains available. | Web accepts shared invitations. The desktop package pin is pending. | Host-issued employee invitation, durable device sessions, status and revocation. |
| Chat and conversations | HTTP starts and resumes threads. Legacy local WebSocket streaming is opt-in with `--stream`. | Chat uses HTTP and can restore a selected thread across reloads. | Employee-owned text turns and history. Concurrent turns in the same thread return `409`. |
| Config | Read the sanitized wrapper and replace complete TOML with `config set --file FILE` or `--file -`. | Read the same wrapper and send TOML on save. Typed revisioned fields are pending. | Admin config routes are outside the enrollment preview. |
| Models and integrations | `gloamy auth key status`, `verify`, `set`, and `clear` handle the API key; Codex OAuth and model commands use the same owner code and shared API. | Shared OpenAI API-key and Codex setup use the one-time host-owner code. The key dialog distinguishes configured, selected, stored, verified, rejected, permission-denied and unavailable states. | Employee catalog reports only OpenAI API and Codex. Credential read/write/verify and Codex OAuth/model routes require owner bearer auth; employee bearer tokens are rejected. Verification uses `GET /v1/models` and does not submit an inference request. |
| Operations | Thin CLI covers selected costs, memory and schedule commands. | The web UI also shows diagnostics, logs, skills and tools. | These routes require scope-aware authorization before enablement. |

The chat request accepts canonical `session_id` and the legacy `thread_id` alias. Use a single field per request. Continue to check contracts and operation coverage against pinned web, desktop, and mobile clients before release. Mobile currently has contract snapshots and a roadmap.

WebSocket upgrade metadata appears in OpenAPI. Bidirectional message behavior still needs a transport-specific frame contract. SSE observability is distinct from the employee-scoped chat stream. Incoming channel webhooks use their adapter's configured authentication and are part of the local gateway inventory.

## Memory settings

`GET /api/settings/memory` and `PATCH /api/settings/memory` use the local gateway’s authentication. The PATCH accepts `backend` and the `revision` returned by GET. HTTP 409 requires a fresh read. Restart applies the stored backend, subject to storage overrides. Shared mode does not expose these operations.

## Skill profiles

The authenticated local gateway lists profile definitions at `GET /api/profiles` and reports package status at `GET /api/profiles/{profile_id}`. `POST /api/profiles/{profile_id}/conversations` allocates a new thread with an immutable catalog revision. Use the returned `thread_id` as `session_id` with `POST /api/chat`. The local session response includes the pinned profile for both empty and populated threads. If a reviewed package changes, profiled turns return 409 before calling the model.

The nine domain profiles share a reviewed macOS computer-use layer. Stage packages from `contrib/skills-macos` under the daemon workspace’s `skills/` directory. A skill becomes available to new conversations only when its package matches the reviewed catalog and its corresponding app is installed; general Mac automation packages require no app. Existing conversations retain the exact package set selected when they started. The daemon verifies package contents against the catalog. Profiles select skill instructions and preserve the daemon’s existing tool authorization. Local profile operations do not appear in the shared employee contract.

The nine portable profiles group 21 Claude-Skills domains and include 42 reviewed inline guides. Their detail response includes source domains, a representative prompt, the pinned source commit and the candidate inventory count. Only the skills in the returned `skills` list are loaded for a new conversation. Start a profile with the CLI or Agent settings:

```sh
gloamy profile list
gloamy profile show finance
gloamy profile start finance
gloamy agent --thread-id THREAD_ID --message 'Draft a budget variance brief from the supplied figures.'
```

Use `python3 scripts/validate-domain-profiles.py /path/to/Claude-Skills` to verify source provenance. Use the built daemon and `python3 scripts/domain-profiles-smoke.py` to check scope and continuation through all nine profiles with a local model fixture. Neither check judges a live model's answer quality.
