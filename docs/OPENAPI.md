# Gloamy Gateway OpenAPI contract

`src/gateway/openapi.rs` builds the canonical OpenAPI 3.1 document. The local daemon publishes the same document at `GET /api/openapi.json`. The shared gateway projects enrollment and text-chat operations from this document. It requires explicit employee session authentication and scopes chat and history to the paired employee.

```sh
cargo run --locked -p gloamyd -- openapi > docs/openapi.json
cargo test --locked --lib gateway::openapi --quiet
```

The checked-in snapshot covers 46 explicit method and path pairs. Stable operation IDs identify operations in client bindings and the parity matrix. The route contract test compares explicit Axum declarations against the generated method/path inventory, including multi-method registrations. Root catch-all responses and the private Unix owner-control socket are outside the published HTTP contract.

## Client parity

| Surface | Thin CLI | Web and desktop UI | Shared gateway |
| --- | --- | --- | --- |
| Health and authentication | Bounded login, status and logout. Legacy pairing remains available. | Web accepts shared invitations. The desktop package pin is pending. | Host-issued employee invitation, durable device sessions, status and revocation. |
| Chat and conversations | HTTP starts and resumes threads. Legacy local WebSocket streaming is opt-in with `--stream`. | Chat uses HTTP and can restore a selected thread across reloads. | Employee-owned text turns and history. Concurrent turns in the same thread return `409`. |
| Config | Read the sanitized wrapper and replace complete TOML with `config set --file FILE` or `--file -`. | Read the same wrapper and send TOML on save. Typed revisioned fields are pending. | Admin config routes are outside the enrollment preview. |
| Models and integrations | Product setup bindings still pending. | Codex OAuth setup and model selection are available in the local UI. | Provider operations are pending. |
| Operations | Thin CLI covers selected costs, memory and schedule commands. | The web UI also shows diagnostics, logs, skills and tools. | These routes require scope-aware authorization before enablement. |

The chat request accepts canonical `session_id` and the legacy `thread_id` alias. Use a single field per request. Continue to check contracts and operation coverage against pinned web, desktop, and mobile clients before release. Mobile currently has contract snapshots and a roadmap.

WebSocket upgrade metadata appears in OpenAPI. Bidirectional message behavior still needs a transport-specific frame contract. SSE observability is distinct from the employee-scoped chat stream. Incoming channel webhooks use their adapter's configured authentication and are part of the local gateway inventory.
