# ADR-0004: Host-owner authentication for shared provider settings

**Status:** Accepted  
**Date:** 2026-12-06

## Context

The shared gateway has durable employee identities and device sessions. OpenAI provider setup and default model changes affect the host runtime and must not be authorized by an employee session. Requiring every settings change to be made at a local terminal would make the web settings interface incomplete.

## Decision

1. The shared daemon issues a one-time owner code only through its private Unix control socket after checking the peer UID against the daemon's effective UID.
2. The owner enters that code in the web settings UI. The shared API exchanges it once for a 15-minute owner token. Codes expire after two minutes. Both codes and sessions are kept in memory and disappear when the daemon stops.
3. The owner token has its own bearer scheme and never stands in for an employee session. It authorizes OpenAI API-key status, setting and removal, Codex OAuth setup, setup inspection and cancellation, Codex model listing, and model selection. Employee sessions continue to authorize employee-scoped chat and the filtered integration status catalog.
4. The browser keeps the owner token only in volatile application memory and revokes it when the owner settings flow ends. The thin CLI requests a code from the same Unix socket, exchanges it through the same OpenAPI routes, and revokes its owner token when the command finishes.
5. Codex App Server orchestration remains deferred.

## Amendment: shared API-key setup and verification

The initial decision kept API-key entry local. This phase supersedes that part: the same one-time host-owner code and owner token now authorize API-key read, write, removal, and explicit verification through OpenAPI. The settings client can inspect source and selection without receiving key material. Verification makes an authenticated `GET /v1/models` request to OpenAI; it sends no prompt or inference request. Codex App Server orchestration remains deferred.

## Consequences

- Shared web and thin CLI clients can use the same daemon API while owner-only changes remain bound to the account that can access the local daemon socket.
- Employee identity is independent of host UID. The host UID is evidence for owner control, not an employee ID mapping.
- A daemon restart invalidates owner codes and sessions. The owner must issue a new code after restart.
- The current owner-code bridge requires Unix-domain sockets. A different control transport needs an equivalent peer-identity proof before Windows support is advertised.
- Packaged desktop settings parity follows the pinned web UI update.
