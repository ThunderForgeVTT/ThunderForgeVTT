# syntax=docker/dockerfile:1
#
# The local AI suite's worker (spec 112), built from the repository root:
#
#   docker build -f apps/thunderforge-local-ai/Dockerfile .
#
# compose.local-ai.yml builds it for you. Only the worker binary is compiled;
# cargo-chef keeps its dependencies in a layer of their own, so a change to
# the worker's code does not rebuild them.

ARG RUST_VERSION=1.100
ARG CARGO_CHEF_VERSION=0.1.78

FROM rust:${RUST_VERSION}-bookworm AS toolchain
ARG CARGO_CHEF_VERSION
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=thunderforge-cargo-registry \
  cargo install cargo-chef --version "${CARGO_CHEF_VERSION}" --locked
WORKDIR /build

# --- what the dependencies are -----------------------------------------------
FROM toolchain AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# --- the dependencies, cached apart from the code ----------------------------
FROM toolchain AS cook
COPY --from=planner /build/recipe.json recipe.json
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=thunderforge-cargo-registry \
  cargo chef cook --release --recipe-path recipe.json -p thunderforge-local-ai

# --- the worker --------------------------------------------------------------
FROM cook AS builder
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=thunderforge-cargo-registry \
  cargo build --release --locked -p thunderforge-local-ai \
  && install -D target/release/thunderforge-local-ai /out/thunderforge-local-ai

# --- what runs ---------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
  && apt-get install --no-install-recommends --yes ca-certificates \
  && rm -rf /var/lib/apt/lists/* \
  && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin worker

COPY --from=builder /out/thunderforge-local-ai /usr/local/bin/thunderforge-local-ai
COPY apps/thunderforge-local-ai/workflows /app/workflows

WORKDIR /app
USER worker

# The worker sends no telemetry of its own (ADR-123); it logs to stdout.
ENV RUST_LOG=info

ENTRYPOINT ["/usr/local/bin/thunderforge-local-ai"]
CMD ["run"]
