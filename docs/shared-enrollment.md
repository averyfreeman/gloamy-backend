# Shared gateway enrollment preview

The shared mode preview gives each employee a durable Gloamy identity and separate device sessions. The originating OS account issues invitations and revokes employees through the private Unix control socket. The daemon checks kernel-reported peer UIDs on that socket.

The shared preview serves health, API discovery, login, session status, and logout. The local gateway still serves the full existing runtime. Shared chat, tools, and settings require employee-scoped authorization and are pending.

## Build and run

```sh
cargo build --locked -p gloamyd -p gloamy-cli
target/debug/gloamyd --config-dir /path/to/shared-config daemon --shared
```

Shared mode binds to loopback. For access from another device, use an HTTPS reverse proxy to forward to the loopback address. The shared API requires explicit credentials even when the proxy connects over loopback. Use a dedicated config directory for the shared daemon. Employees, invitations, and hashed sessions are stored in its private `employee-sessions` directory.

The host owner can issue a new employee invitation or invite a second device for an existing employee. Each invitation expires after ten minutes and can be redeemed once. Treat the returned code as a credential.

```sh
target/debug/gloamyd --config-dir /path/to/shared-config invite
target/debug/gloamyd --config-dir /path/to/shared-config invite --employee-id EMPLOYEE_ID
target/debug/gloamy-cli --url https://gateway.example login
target/debug/gloamy-cli status
target/debug/gloamy-cli logout
target/debug/gloamyd --config-dir /path/to/shared-config revoke-employee EMPLOYEE_ID
```

For login, provide the invitation through `GLOAMY_PAIRING_CODE` or `--code`. Use `--client-config` to keep a dedicated connection profile for this daemon. Device logout revokes its server session and clears the saved token. Owner revocation invalidates all sessions and pending invitations for that employee. Restarting the daemon preserves revocation and unexpired sessions.

Run `python3 scripts/shared-enrollment-smoke.py` from the repository root after building both binaries. The script uses fixture credentials, a temporary configuration on loopback and an ephemeral TLS reverse proxy.
