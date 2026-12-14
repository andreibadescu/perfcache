# The perfcache image: the release binary on a distroless base, running as a
# non-root user with no shell. Both base images are multi-arch and pinned by
# digest, so this builds linux/amd64 and linux/arm64.
#
#   docker build --build-arg REVISION=$(git rev-parse HEAD) -t perfcache .
#   docker run --rm -p 7470:7470 -p 7471:7471 perfcache

# rust:1.100.1-slim-bookworm
FROM rust@sha256:e7e97f5b70b6b2ddad4aa07a235d2cf56863618ea254483aebf9e93fbac6f3bc AS build
# The image's own toolchain, so rust-toolchain.toml does not fetch lint components.
ENV RUSTUP_TOOLCHAIN=1.100.1 CARGO_TERM_COLOR=never
# Let the SBOM scanner see this stage, where Cargo.lock names every crate.
ARG BUILDKIT_SBOM_SCAN_STAGE=true
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p perfcache-cli \
    && install -D -m 0755 target/release/perfcache /out/perfcache

# The binary alone, for release archives:
#   docker buildx build --target binary --output type=local,dest=dist .
FROM scratch AS binary
COPY --from=build /out/perfcache /perfcache

# The runtime image, the default target. gcr.io/distroless/cc-debian13:nonroot. The binary, built against Debian 12's
# older glibc, runs on Debian 13's.
FROM gcr.io/distroless/cc-debian13@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG REVISION=unknown
LABEL org.opencontainers.image.title="perfcache" \
      org.opencontainers.image.description="Two-tier cache server: a shared L2 that keeps in-process L1 caches coherent" \
      org.opencontainers.image.source="https://github.com/andreibadescu/perfcache" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.revision="${REVISION}"
COPY --from=build /out/perfcache /usr/local/bin/perfcache
USER 65532:65532
EXPOSE 7470 7471
ENTRYPOINT ["/usr/local/bin/perfcache"]
CMD ["server"]
