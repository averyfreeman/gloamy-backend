<div align="center">
   <h1>Owly</h1>
</div>

> [!WARNING]
> **Owly is currently in active development.**
> This is an early preview. Expect breaking changes, frequent updates, and evolving core subsystem contracts as we move toward a stable 1.0 release.

<p align="center">
  <img src="https://res.cloudinary.com/diekemzs9/image/upload/v1774631483/hairy_gloam-3_den5zj.png" alt="Owly Mascot" width="250"/>
</p>


# Intro
When the claws 🦞 are asleep the gloamies 🦉 come out to play !

Hi I'm Owly, I execute tasks on your behalf without deleting your stuff, leaking your private business, oh and I'm lightweight unlike that damn lobster  (openclaw).

# Overview
![Mobile](assets/mobile_shots.png)
![Desktop](assets/desktop.png)


Owly is built around explicit subsystem contracts:

- `Provider` for model backends
- `Channel` for messaging platforms
- `Tool` for execution surfaces
- `Memory` for persistence and recall
- `Observer` for observability
- `RuntimeAdapter` for runtime isolation

The project goal is simple: Local first agents for real-world tasks

## What Owly Does

Owly can:

- chat with you in your terminal
- stay running in the background to handle messages
- control apps on your pc with permissions
- let desktop and external API clients connect through the gateway
- use different AI models to answer questions
- run tools and scripts on your computer or online, safely
- remember things between sessions

Out of the box, the runtime supports:

- local CLI usage
- channel-based operation through providers such as Telegram, Discord, Slack, Matrix, WhatsApp, iMessage, Email, IRC, Nostr, and others
- OpenAI-compatible and non-OpenAI model providers
- SQLite, Markdown, Lucid, PostgreSQL, and no-op memory modes

## Supported Hosts

Owly releases and CI maintain these generic PC-class host targets:

| Host label | Rust target |
|---|---|
| `linux-amd64` | `x86_64-unknown-linux-gnu` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` |
| `aarch64-darwin` | `aarch64-apple-darwin` |

Embedded boards, microcontrollers, firmware, Android, Windows, Intel macOS, and alternate Linux ABIs are outside the maintained support set.

## Project Shape

High-level repository map:

- [`src/main.rs`](src/main.rs): CLI entrypoint and command routing
- [`src/lib.rs`](src/lib.rs): shared exports and command enums
- [`src/agent/`](src/agent): orchestration loop
- [`src/config/`](src/config): config schema, loading, merging, env overrides
- [`src/providers/`](src/providers): model provider implementations and factory wiring
- [`src/channels/`](src/channels): channel integrations
- [`src/tools/`](src/tools): tool execution surface
- [`src/memory/`](src/memory): memory backends
- [`src/security/`](src/security): policy, pairing, secret handling
- [`src/gateway/`](src/gateway): HTTP and websocket gateway
- [`src/runtime/`](src/runtime): runtime adapters
- [Owly Web UI](https://github.com/search?q=owly-fork-ui&type=repositories): standalone Vue client
- [Owly Desktop](https://github.com/search?q=owly-fork-desktop-ui&type=repositories): standalone Tauri client
- [`docs/`](docs): operator, reference, and contribution docs

## Key Properties

- Trait-driven architecture
- Secure-by-default runtime behavior
- Small binary and low runtime overhead
- Explicit config and CLI contracts
- Swappable providers, channels, memory backends, and tools
- Deterministic, Rust-first deployment model

## Quick Start

### Prerequisites

You need:

- a working Rust toolchain
- standard platform build tools
- an API key or local model endpoint, depending on your provider

On macOS:

```bash
xcode-select --install
```

On Debian or Ubuntu:

```bash
sudo apt install build-essential pkg-config
```

Install Rust:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup default stable
```

Verify:

```bash
rustc --version
cargo --version
```

### Install

Install from [crates.io](https://crates.io/crates/owly):

```bash
cargo install owly --locked
```

Then run full onboarding:

```bash
owly onboard --interactive
```

If you prefer to run from source, clone the repository and start onboarding:

```bash
git clone https://github.com/iBz-04/owly.git
cd owly
cargo run -- onboard --interactive
```

The crates.io install is the recommended default for end users. The source path is better when you want to develop, patch, or test unreleased changes.

The full onboarding flow lets you:

- choose your provider and default model
- configure channels
- set memory behavior
- create workspace identity files
- avoid partial setup drift

After onboarding, start a direct CLI session:

```bash
cargo run -- agent
```

If you want persistent channel operation after setup:

```bash
cargo run -- daemon
```

### Bootstrap Script

If you prefer the bootstrap path:

```bash
./bootstrap.sh --interactive-onboard
```

Useful bootstrap variants:

```bash
./bootstrap.sh
./bootstrap.sh --install-system-deps --install-rust
./bootstrap.sh --prefer-prebuilt
./bootstrap.sh --prebuilt-only
./bootstrap.sh --docker
```

Reference: [`docs/one-click-bootstrap.md`](docs/one-click-bootstrap.md)

### Docker

To run the agent daemon as a container:

```bash
cp .env.example .env
```

Add a provider API key to `.env`, then:

```bash
docker compose up -d --build
```

The gateway API is available at <http://127.0.0.1:42617>. It is bound to
loopback. On first start the gateway prints a one-time pairing code — read it
with `docker compose logs owly` and enter it in a client. The web and desktop
clients are released independently from this backend repository.

Reference: [`docs/docker-deployment.md`](docs/docker-deployment.md)

### Non-Interactive Setup

If you already know exactly what you want, you can skip the full wizard. Replace `synthetic-model-037` with an ID from provider discovery or your verified catalog:

```bash
cargo run -- onboard --api-key YOUR_OPENAI_KEY --provider openai --model synthetic-model-037
```

This path is faster, but the interactive onboarding flow is the better default for first setup.

## Migrating from OpenClaw

Owly can import memory from an existing OpenClaw workspace into your current Owly workspace.

Preview the migration first:

```bash
cargo run -- migrate openclaw --dry-run
```

Run the import:

```bash
cargo run -- migrate openclaw
```

Use a custom OpenClaw workspace path if needed:

```bash
cargo run -- migrate openclaw --source /path/to/openclaw/workspace
```

What the migration does:

- reads importable memory from `~/.openclaw/workspace` by default
- imports entries from `memory/brain.db`, `MEMORY.md`, and `memory/*.md`
- skips unchanged entries on re-run and renames conflicting keys deterministically
- creates a backup of the target Owly memory before writing

What it does not do:

- it does not migrate arbitrary workspace files
- it does not convert OpenClaw config into Owly `config.toml`

If you want a safe preview of the candidate entries without writing data, use `--dry-run`.

## Independent UI Projects

The [Owly Web UI](https://github.com/search?q=owly-fork-ui&type=repositories) and
[Owly Desktop](https://github.com/search?q=owly-fork-desktop-ui&type=repositories) are
maintained in separate repositories. Both use the daemon's REST and SSE API;
the desktop project also bundles a versioned daemon binary for supported hosts.

## Running Modes

### Interactive CLI

Start a direct chat session:

```bash
cargo run -- agent
```

Run a one-shot prompt:

```bash
cargo run -- agent -m "Summarize today's logs"
```

Override provider and model for one run:

```bash
cargo run -- agent --provider openai --model synthetic-model-037 -m "hello"
```

### Daemon

Run the long-lived runtime:

```bash
cargo run -- daemon
```

The daemon starts:

- configured channels
- gateway server
- heartbeat
- scheduler

Use this mode when you want Telegram or other channels to stay online.

### Service

Use the service commands when you want Owly to run as an OS-managed background service:

```bash
owly service install
owly service start
owly service restart
owly service status
```

This is the right choice for always-on use and boot persistence.

- `owly service install` registers the service with your OS
- `owly service start` starts the installed service
- `owly service restart` reloads it after config changes
- `owly daemon` runs the runtime directly in your terminal without OS service management

### Gateway

Run only the local gateway:

```bash
cargo run -- gateway
```

The gateway exposes HTTP, webhook, and websocket endpoints for external integrations. It no longer serves a browser dashboard.

### Channels Only

Run the configured channels without the full daemon stack:

```bash
cargo run -- channel start
```

## First-Time Configuration

The primary setup command is:

```bash
owly onboard
```

Common variants:

```bash
owly onboard --interactive
owly onboard --channels-only
owly onboard --force
owly onboard --api-key YOUR_KEY --provider openai --model synthetic-model-037
```

If you already have a config and only want to wire channels, use:

```bash
owly onboard --channels-only
```

## Channels

Owly supports multiple inbound and outbound channels. Channel setup is stored in config, and the daemon uses that config at runtime.

Typical flow:

1. Run `owly onboard --channels-only`
2. Configure Telegram, Discord, Slack, WhatsApp, or another channel
3. Start `owly daemon`
4. Verify with `owly status` and `owly channel doctor`

Important operational note:

- `owly agent` is for direct CLI use
- `owly daemon` is what you run for persistent channel operation in the foreground
- `owly service` is what you run when you want the OS to manage the daemon and start it on boot

Canonical reference: [`docs/channels-reference.md`](docs/channels-reference.md)

## Configuration

Default config location:

```text
~/.owly/config.toml
```

Default workspace:

```text
~/.owly/workspace
```

Minimal example:

```toml
api_key = "sk-..."
default_provider = "openai"
default_model = "synthetic-model-037"
default_temperature = 0.7

[memory]
backend = "sqlite"
auto_save = true
embedding_provider = "none"
vector_weight = 0.7
keyword_weight = 0.3
```

Notes:

- `default_provider` controls the main runtime provider
- `default_model` controls the default model for CLI, channel, and daemon flows
- `default_temperature` may be ignored by some providers or models
- several settings can also be overridden by environment variables

Canonical reference: [`docs/config-reference.md`](docs/config-reference.md)

## Provider Model

Owly supports:

- direct providers such as OpenAI, Anthropic, Gemini, Groq, Mistral, DeepSeek, Venice, GLM, Qwen, and others
- OpenAI-compatible custom endpoints
- provider aliases and routed model configuration
- subscription-native auth flows for supported providers

Examples:

```bash
owly agent --provider openai --model synthetic-model-037 -m "hello"
owly agent --provider anthropic -m "hello"
owly agent --provider openai-codex --model YOUR_DISCOVERED_MODEL_ID -m "hello"
```

References:

- [`docs/providers-reference.md`](docs/providers-reference.md)
- [`docs/custom-providers.md`](docs/custom-providers.md)

## Authentication

Owly stores auth per provider and per profile, so you can keep separate accounts for different workflows and switch between them explicitly.

Supported login flows:

- **OpenAI Codex**
  - Login with `owly auth login --provider openai-codex --device-code`
  - Use browser / callback flow if you prefer a normal OAuth redirect
  - Refresh tokens with `owly auth refresh --provider openai-codex --profile default`
- **Gemini**
  - Login with `owly auth login --provider gemini --profile default`
  - Device-code flow is available for headless setups
  - Refresh tokens with `owly auth refresh --provider gemini --profile default`
- **Anthropic**
  - Paste a subscription or setup token with `owly auth paste-token --provider anthropic --profile default --auth-kind authorization`
  - `--auth-kind` can be omitted when Owly can auto-detect the token style

Useful auth management commands:

```bash
owly auth status
owly auth list
owly auth use --provider openai-codex --profile work
owly auth logout --provider anthropic --profile default
```

Notes:

- `auth use` changes the active profile for a provider.
- `auth status` shows active profiles, token kind, and expiry information.
- `auth refresh` only applies to OAuth-based profiles like OpenAI Codex and Gemini.
- `auth list` is helpful when you want to see all stored profiles before switching.

## Security Model

Owly is designed to fail closed where practical.

Important defaults:

- localhost-first binding
- explicit pairing for gateway auth flows
- workspace-scoped file access
- deny-by-default channel allowlists
- encrypted secret support
- explicit security policy for tool and command execution

Operational guidance:

- do not expose the gateway directly without understanding the bind and tunnel settings
- use allowlists for channels instead of wide-open routing
- keep secrets in config or environment variables, not in workspace files
- review tool and command permissions before enabling broad autonomy
- `allowed_commands` is runtime-updatable through config reload, so you can tighten or widen shell access without restarting the daemon

References:

- [`docs/security/README.md`](docs/security/README.md)
- [`docs/operations-runbook.md`](docs/operations-runbook.md)
- [`docs/troubleshooting.md`](docs/troubleshooting.md)

## Memory

Supported memory backends include:

- SQLite
- Markdown
- Lucid
- PostgreSQL
- `none`

SQLite is the usual default because it gives:

- local persistence
- keyword and vector search support
- practical low-friction setup

Reference: [`docs/config-reference.md`](docs/config-reference.md)

## Commands You Will Actually Use

```bash
owly status
owly doctor
owly channel doctor
owly agent
owly daemon
owly gateway
owly onboard --interactive
owly onboard --channels-only
owly auth status
owly service install
owly service status
owly service restart
```

Canonical command reference: [`docs/commands-reference.md`](docs/commands-reference.md)

## Development

Recommended local validation:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Preferred full local validation path when available:

```bash
./dev/ci.sh all
```

Useful development commands:

```bash
cargo run -- status
cargo run -- doctor
cargo run -- agent -m "hello"
cargo run -- daemon
```

If you are working on docs, start here:

- [`docs/README.md`](docs/README.md)
- [`docs/SUMMARY.md`](docs/SUMMARY.md)

If you want Owly to stay running after reboot, use `owly service install` and `owly service start` instead of running `cargo run -- daemon` manually.

## Documentation Map

Start from the docs hub:

- Docs hub: [`docs/README.md`](docs/README.md)
- Unified TOC: [`docs/SUMMARY.md`](docs/SUMMARY.md)
- Feature overview: [`docs/feature-overview.md`](docs/feature-overview.md)
- Getting started: [`docs/getting-started/README.md`](docs/getting-started/README.md)
- Reference: [`docs/reference/README.md`](docs/reference/README.md)
- Operations: [`docs/operations/README.md`](docs/operations/README.md)
- Security: [`docs/security/README.md`](docs/security/README.md)
- Contributing workflow: [`docs/pr-workflow.md`](docs/pr-workflow.md)

High-signal runtime references:

- [`docs/commands-reference.md`](docs/commands-reference.md)
- [`docs/providers-reference.md`](docs/providers-reference.md)
- [`docs/channels-reference.md`](docs/channels-reference.md)
- [`docs/config-reference.md`](docs/config-reference.md)
- [`docs/operations-runbook.md`](docs/operations-runbook.md)
- [`docs/troubleshooting.md`](docs/troubleshooting.md)

## Official Repository

Official source of truth:

- [https://github.com/iBz-04/owly](https://github.com/iBz-04/owly)

If you encounter impersonation or a misleading fork, open an issue in the official repository.

## Contributing

If you want to contribute:

- review [`AGENTS.md`](AGENTS.md) for repository engineering expectations
- read [`docs/pr-workflow.md`](docs/pr-workflow.md)
- use [`docs/reviewer-playbook.md`](docs/reviewer-playbook.md) for review standards

Good entry points:

- new provider in `src/providers/`
- new channel in `src/channels/`
- new tool in `src/tools/`
- new memory backend in `src/memory/`
- new observer in `src/observability/`

## License

Owly is licensed under [MIT](LICENSE).

# Contact
reach me @  `issakaibrahimrayamah@gmail.com`

Ask questions in [GitHub Discussions](https://github.com/iBz-04/owly/discussions)
