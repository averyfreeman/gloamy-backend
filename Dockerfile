# syntax=docker/dockerfile:1.7

# Owly container image.
#
# Stages:
#   builder  — compiles the `owly` binary
#   runtime  — shared production runtime layer (binary + data dir + non-root user)
#   dev      — runtime plus an interactive shell and the CLI tools dev workflows expect
#   release  — final/default stage; what gets published to GHCR
#
# Stage names are a contract. These consumers build specific targets:
#   scripts/bootstrap.sh --docker  → --target release, passes `onboard ...` as args
#   dev/docker-compose.yml         → --target dev
#   dev/ci.sh docker-smoke         → --target dev, runs `--version`
#   .github/workflows/release.yml  → default (last) stage, linux/amd64 + linux/arm64

# ══════════════════════════════════════════════════════════════════════════════
# builder
# ══════════════════════════════════════════════════════════════════════════════
# Pinned to trixie so the runtime stage below can share the same glibc.
FROM rust:1.99.1-slim-trixie AS builder

# build-essential + pkg-config: C toolchain for the bundled SQLite and `ring`.
# git: crates resolved from git and build scripts that read repository metadata.
# TLS is rustls throughout, so no OpenSSL development headers are needed.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        git \
        pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build
COPY . .

# Cache mount ids include the target arch so parallel multi-arch builds do not
# contend over one cargo directory. The binary is copied out inside the same RUN
# because cache mounts are not persisted into the resulting layer.
ARG TARGETARCH
RUN --mount=type=cache,id=owly-cargo-registry-${TARGETARCH},target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=owly-cargo-git-${TARGETARCH},target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=owly-target-${TARGETARCH},target=/build/target,sharing=locked \
    cargo build --release --locked --bin owly \
    && cp target/release/owly /usr/local/bin/owly

# ══════════════════════════════════════════════════════════════════════════════
# runtime
# ══════════════════════════════════════════════════════════════════════════════
FROM debian:trixie-slim AS runtime

# ca-certificates: outbound TLS to model providers.
# curl, git, jq: present in the default `autonomy.allowed_commands` allowlist, so
#   the shell tool is usable out of the box instead of failing on a missing binary.
# tzdata: cron schedules resolve local timezones.
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        git \
        jq \
        tzdata \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/local/bin/owly /usr/local/bin/owly

# Config resolution is `$HOME/.owly/config.toml`, so pointing HOME at
# /owly-data keeps every mutable path under a single mount point.
ENV HOME=/owly-data \
    OWLY_WORKSPACE=/owly-data/workspace

# The image defaults to uid 1000, but scripts/bootstrap.sh runs it with
# `--user $(id -u):$(id -g)`. HOME and the workspace are world-writable so those
# arbitrary uids can still work; .owly is not, because it holds the encrypted
# secret store. Callers running as another uid bind-mount their own .owly over
# it, which is exactly what bootstrap does.
RUN useradd --uid 1000 --home-dir /owly-data --shell /bin/bash owly \
    && mkdir -p /owly-data/.owly /owly-data/workspace \
    && chown -R 1000:1000 /owly-data \
    && chmod 0777 /owly-data /owly-data/workspace \
    && chmod 0700 /owly-data/.owly

USER 1000
WORKDIR /owly-data/workspace

# Gateway default. Publishing this port is left to the caller; docker-compose.yml
# binds it to host loopback only.
EXPOSE 42617

# `owly` as entrypoint means `docker run <image> --version` and
# `docker run <image> onboard --api-key ...` both work, which bootstrap and the
# docker-smoke check rely on.
ENTRYPOINT ["owly"]
CMD ["--help"]

# ══════════════════════════════════════════════════════════════════════════════
# dev
# ══════════════════════════════════════════════════════════════════════════════
FROM runtime AS dev

# Tooling for `dev/cli.sh agent` (interactive exec) and for agent shell commands
# during development. Deliberately absent from the release stage to keep the
# published image small.
USER root
RUN apt-get update && apt-get install -y --no-install-recommends \
        iputils-ping \
        less \
        nano \
        procps \
        python3 \
        ripgrep \
        unzip \
        vim-tiny \
        zip \
    && rm -rf /var/lib/apt/lists/*
USER 1000

# ══════════════════════════════════════════════════════════════════════════════
# release  (default target)
# ══════════════════════════════════════════════════════════════════════════════
FROM runtime AS release

ARG VERSION=dev
LABEL org.opencontainers.image.title="owly" \
      org.opencontainers.image.description="Rust-first autonomous agent runtime for CLI, channels, and gateway workflows." \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.source="https://github.com/iBz-04/owly" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
