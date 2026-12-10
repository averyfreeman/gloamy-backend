# macOS Update and Uninstall Guide

This page documents supported update and uninstall procedures for Owly on macOS (OS X).

Last verified: **February 22, 2026**.

## 1) Check current install method

```bash
which owly
owly --version
```

Typical locations:

- Homebrew: `/opt/homebrew/bin/owly` (Apple Silicon) or `/usr/local/bin/owly` (Intel)
- Cargo/bootstrap/manual: `~/.cargo/bin/owly`

If both exist, your shell `PATH` order decides which one runs.

## 2) Update on macOS

### A) Homebrew install

```bash
brew update
brew upgrade owly
owly --version
```

### B) Clone + bootstrap install

From your local repository checkout:

```bash
git pull --ff-only
./bootstrap.sh --prefer-prebuilt
owly --version
```

If you want source-only update:

```bash
git pull --ff-only
cargo install --path . --force --locked
owly --version
```

### C) Manual prebuilt binary install

Re-run your download/install flow with the latest release asset, then verify:

```bash
owly --version
```

## 3) Uninstall on macOS

### A) Stop and remove background service first

This prevents the daemon from continuing to run after binary removal.

```bash
owly service stop || true
owly service uninstall || true
```

Service artifacts removed by `service uninstall`:

- `~/Library/LaunchAgents/com.owly.daemon.plist`

### B) Remove the binary by install method

Homebrew:

```bash
brew uninstall owly
```

Cargo/bootstrap/manual (`~/.cargo/bin/owly`):

```bash
cargo uninstall owly || true
rm -f ~/.cargo/bin/owly
```

### C) Optional: remove local runtime data

Only run this if you want a full cleanup of config, auth profiles, logs, and workspace state.

```bash
rm -rf ~/.owly
```

## 4) Verify uninstall completed

```bash
command -v owly || echo "owly binary not found"
pgrep -fl owly || echo "No running owly process"
```

If `pgrep` still finds a process, stop it manually and re-check:

```bash
pkill -f owly
```

## Related docs

- [One-Click Bootstrap](../one-click-bootstrap.md)
- [Commands Reference](../commands-reference.md)
- [Troubleshooting](../troubleshooting.md)
