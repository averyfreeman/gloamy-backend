# Shared gateway preview

The shared mode preview gives each employee a durable Gloamy identity and separate device sessions. The originating OS account issues invitations and revokes employees through the private Unix control socket. The daemon checks kernel-reported peer UIDs on that socket.

The shared gateway serves enrollment, session management, text chat with private conversation history, and a host-owner settings surface for ChatGPT sign-in and model selection. Conversation history belongs to the paired employee and is available on their other paired devices. Each conversation retains its most recent 100 messages. Provider changes require a one-time owner code issued by the local Unix control socket; employee sessions cannot authorize them. The host-issued owner session is short-lived, volatile, and separate from employee identities.

## Build and run

The preview lives on `feat/shared-gateway`. From either backend checkout, resolve its worktree and point Cargo at that worktree's manifest. This also selects the correct binary when the main checkout has a local `target/debug/gloamyd`.

```sh
preview_worktree=$(git worktree list --porcelain | awk '
  /^worktree / { checkout = substr($0, 10) }
  $0 == "branch refs/heads/feat/shared-gateway" { print checkout; exit }
')
if [ -n "$preview_worktree" ]; then
  cargo run --locked --manifest-path "$preview_worktree/Cargo.toml" -p gloamyd -- \
    --config-dir "$HOME/.gloamy-shared-preview" daemon --shared
else
  printf '%s\n' 'The feat/shared-gateway worktree is missing.' >&2
fi
```

The daemon prints its loopback URL when it is ready. Stop it with Ctrl-C.

Shared mode binds to loopback. For access from another device, use an HTTPS reverse proxy to forward to the loopback address. The shared API requires explicit credentials even when the proxy connects over loopback. Use a dedicated config directory for the shared daemon. Employees, invitations, and hashed sessions are stored in its private `employee-sessions` directory.

The host owner can issue a new employee invitation or invite a second device for an existing employee. Each invitation expires after ten minutes and can be redeemed once. Treat the returned code as a credential.

Run the following commands in a second terminal from the `feat/shared-gateway` worktree. Use the same config directory passed to the daemon.

```sh
cargo build --locked -p gloamy-cli
target/debug/gloamyd --config-dir "$HOME/.gloamy-shared-preview" invite
target/debug/gloamyd --config-dir "$HOME/.gloamy-shared-preview" invite --employee-id EMPLOYEE_ID
target/debug/gloamyd --config-dir "$HOME/.gloamy-shared-preview" owner-code
target/debug/gloamy-cli --url https://gateway.example login
target/debug/gloamy-cli status
target/debug/gloamy-cli agent --message "Draft an agenda for a project kickoff"
target/debug/gloamy-cli history
target/debug/gloamy-cli agent --thread-id THREAD_ID --message "Add time estimates"
target/debug/gloamy-cli logout
target/debug/gloamyd --config-dir "$HOME/.gloamy-shared-preview" revoke-employee EMPLOYEE_ID
```

To configure an OpenAI API key or sign in to ChatGPT from the web settings screen, run `gloamyd owner-code` on the daemon host and paste the printed code into the prompt. The code expires after two minutes and can be exchanged once. The resulting owner token lasts 15 minutes, stays only in web app memory, and is revoked when the settings dialog closes or the session expires. API-key status reports its source, whether API-key auth is selected, and whether a config-stored key can be removed; the value is never returned. Gloamy stores this key in a dedicated encrypted `openai_api_key` field so it cannot overwrite or be sent as another provider's generic `api_key`. A legacy generic key counts as an OpenAI key only while OpenAI is the selected provider. Explicit verification calls OpenAI's models-list endpoint without sending an inference request. `gloamy auth login openai-codex` uses the same local control socket and shared HTTP API; when the CLI profile directory is not the daemon config directory, set `GLOAMY_DAEMON_CONFIG_DIR` or pass `--daemon-config-dir`.

For login, provide the invitation through `GLOAMY_PAIRING_CODE` or `--code`. Use `--client-config` to keep a dedicated connection profile for this daemon. Device logout revokes its server session and clears the saved token. Owner revocation invalidates all sessions and pending invitations for that employee. Restarting the daemon preserves revocation and unexpired sessions.

The web app accepts the same invitation in Authentication. Its Chat screen starts a new conversation or opens a selected history entry. An employee can resume a CLI-created thread from the web sidebar. Chat returns completed text replies. Streaming progress, cancellation, and host tool approvals are later stages.

The thin CLI exposes the same provider operations. `gloamy auth key status` reports whether an API key is configured, its source, and whether API-key auth is selected; `gloamy auth key verify` checks the key without an inference request. `gloamy auth key set` prompts without echo, `gloamy auth key set --from-env` explicitly imports `OPENAI_API_KEY`, and `gloamy auth key clear` removes only the key stored in Gloamy configuration. These commands issue and revoke a temporary owner session through the same local socket and API used by the web dialog.

Run `python3 scripts/shared-enrollment-smoke.py` from the repository root after building both binaries. The script uses fixture credentials, a temporary configuration on loopback and an ephemeral TLS reverse proxy.
