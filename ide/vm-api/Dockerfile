# syntax=docker/dockerfile:1.7
# Hardened rootless PRPL native API & LSP container (uid 10001, read-only rootfs, no internet).
FROM python:3.13-slim
RUN useradd -u 10001 -r -s /usr/sbin/nologin prpl \
    && mkdir -p /app \
    && chmod 0555 /app
COPY --from=prpl_bin --chmod=0555 prpl /usr/local/bin/prpl
COPY --chmod=0444 ide/vm-api/server.py ide/vm-api/api_messages.py ide/vm-api/api_config.py /app/
ENV PRPL_BIN=/usr/local/bin/prpl \
    PRPL_IDE_HOST=0.0.0.0 \
    PRPL_IDE_PORT=8081 \
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1
USER 10001:10001
EXPOSE 8081
ENTRYPOINT ["python3", "/app/server.py"]
