# A self-hostable archcar daemon: the CLI and the daemon built from this
# repository, on a slim Debian with the tools the daemon shells out to.
# Serve it behind the compose file next to this Dockerfile, which puts a
# certificate-managing proxy (Caddy) in front — the daemon itself speaks
# cleartext HTTP and trusts the proxy for TLS.

FROM rust:1-trixie AS builder
WORKDIR /src
# rust-toolchain.toml pins the toolchain; rustup fetches it on first use.
COPY . .
RUN cargo build --release --locked -p archductor -p archcar

FROM debian:trixie-slim
# git: worktrees are the product. gh: pull-request features. curl: the
# container healthcheck. ca-certificates: both of the above over TLS.
RUN apt-get update -q \
    && apt-get install -y --no-install-recommends git gh curl ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --user-group archductor \
    # Pre-create the state roots owned by the daemon user: it cannot mkdir at
    # /, and a named volume mounted here inherits this ownership.
    && install -d -o archductor -g archductor /data /state
COPY --from=builder /src/target/release/archcar /src/target/release/archductor /usr/local/bin/

USER archductor
# Everything the daemon writes lands in these three, so volumes on them are
# the whole backup story: repositories and worktrees under the home, the
# database under data, tokens and logs under state.
ENV HOME=/home/archductor \
    XDG_DATA_HOME=/data \
    XDG_STATE_HOME=/state \
    ARCHDUCTOR_ARCHCAR_HTTP=0.0.0.0:7462
EXPOSE 7462
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s \
    CMD curl -fsS http://127.0.0.1:7462/healthz || exit 1
ENTRYPOINT ["archcar"]
