# Hardened rootless PRPL native API & LSP container (uid 10001, read-only rootfs).
FROM rust:1.88-slim AS builder
WORKDIR /src
COPY . .
RUN cargo build --release -p prpl-cli

FROM python:3.12-slim
RUN useradd -u 10001 -r -s /usr/sbin/nologin prpl
COPY --from=builder /src/target/release/prpl /usr/local/bin/prpl
COPY ide/vm-api/server.py /app/server.py
ENV PRPL_BIN=/usr/local/bin/prpl PRPL_IDE_HOST=0.0.0.0 PRPL_IDE_PORT=8081
USER 10001:10001
EXPOSE 8081
ENTRYPOINT ["python3", "/app/server.py"]
