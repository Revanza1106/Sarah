# syntax=docker/dockerfile:1

# ---------- Tahap build ----------
FROM rust:1.100-slim-trixie AS builder

WORKDIR /app

# VM container ini dipakai bersama banyak service lain. Paralelisme cargo
# dibatasi supaya build tidak menghabiskan memori dan memicu OOM killer
# yang membunuh container milik project lain.
ENV CARGO_BUILD_JOBS=2

# Dependensi di-cache terpisah dari source supaya perubahan kode tidak
# memicu build ulang seluruh crate.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src ./src
COPY prompts ./prompts
# Sentuh main.rs agar cargo tahu source berubah setelah langkah dummy di atas.
RUN touch src/main.rs && cargo build --release --locked

# ---------- Tahap runtime ----------
FROM debian:trixie-slim AS runtime

# Hanya sertifikat CA yang dibutuhkan: TLS ditangani rustls di dalam binary,
# jadi tidak ada ketergantungan pada OpenSSL sistem.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# Service berjalan sebagai pengguna biasa, bukan root.
RUN useradd --system --uid 10001 --create-home appuser

WORKDIR /app
COPY --from=builder /app/target/release/cms-ai-service /usr/local/bin/cms-ai-service
COPY connectors ./connectors
COPY static ./static

USER appuser
EXPOSE 8080

ENV BIND_ADDR=0.0.0.0:8080 \
    CONNECTORS_PATH=/app/connectors \
    STATIC_DIR=/app/static \
    RUST_LOG=info,cms_ai_service=debug

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/ai/health || exit 1

ENTRYPOINT ["/usr/local/bin/cms-ai-service"]
