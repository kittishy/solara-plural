# solara-server container image (Koyeb free instance target).
# Build context is the workspace root (rust/):  docker build -f rust/Dockerfile rust/
FROM rust:1.94-slim AS builder
WORKDIR /app
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config libssl-dev \
 && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release --locked -p solara-server

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libssl3 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --uid 10001 app
COPY --from=builder /app/target/release/solara-server /usr/local/bin/solara-server
USER app
ENV SOLARA_BIND_HOST=0.0.0.0
# Koyeb injects PORT (default 8000); the server reads PORT with a 39180 fallback.
EXPOSE 8000
CMD ["solara-server"]
