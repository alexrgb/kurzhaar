# Builds one binary of the Rust workspace into a small runtime image.
#   docker build -f deploy/docker/rust.Dockerfile --build-arg PACKAGE=kurzhaar-consumer --build-arg BIN=consumer .
# The build context is the repository root.
FROM rust:1-bookworm AS build
ARG PACKAGE
ARG BIN
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY services ./services
# The public API builds the shared query templates into its binary (ADR-12D0).
COPY schema/templates ./schema/templates
# `locked`: images built at the same time take turns, instead of unpacking the same crate twice.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p "${PACKAGE}" \
 && cp "target/release/${BIN}" /usr/local/bin/service

FROM debian:bookworm-slim
# CA certificates: the clients verify TLS against the system's roots.
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --no-create-home --uid 10001 kurzhaar
COPY --from=build /usr/local/bin/service /usr/local/bin/service
USER 10001
ENTRYPOINT ["/usr/local/bin/service"]
