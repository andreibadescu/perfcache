# Development container for perfcache, built and run by scripts/dev-vm in the
# perfcache VM. Every tool is pinned. Never a production image: delivery builds its own.
FROM ubuntu@sha256:73b999393d07f2bf65a40373778a44dc9a6d54ad7718d29247d8ff9413c4d6a8

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends build-essential pkg-config git ca-certificates curl python3 \
    && rm -rf /var/lib/apt/lists/*

# kind needs Docker, which this container never gets. It runs in the lab VM.
COPY scripts/install-tools scripts/tools.lock /tmp/tools/
RUN sh /tmp/tools/install-tools /tmp/tools/tools.lock kind && rm -rf /tmp/tools

# The OpenSpec CLI for ./check, from a lockfile with integrity hashes, no package scripts.
COPY scripts/install-openspec devenv/openspec/package.json devenv/openspec/package-lock.json /tmp/openspec/
RUN sh /tmp/openspec/install-openspec /tmp/openspec && rm -rf /tmp/openspec

# The toolchain from rust-toolchain.toml, owned by root and read-only to the user.
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
COPY rust-toolchain.toml /tmp/toolchain/
WORKDIR /tmp/toolchain
RUN rustup-init -y -q --no-modify-path --default-toolchain none --profile minimal \
    && rustup toolchain install \
    && rm -rf /tmp/toolchain/* /opt/cargo/registry \
    && chmod -R a+rX,go-w /opt/rustup /opt/cargo

# scripts/dev-vm overrides the user with the VM user and CARGO_HOME with target/cargo-home.
ENV STARTER_WORKSPACE=1 HOME=/tmp GIT_OPTIONAL_LOCKS=0
USER 65532:65532
WORKDIR /tmp
# Short-lived command containers, so there is no service to check.
HEALTHCHECK NONE
