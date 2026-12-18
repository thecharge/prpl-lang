# Hardened static PRPL Web IDE frontend + reverse proxy (uid 10001, read-only rootfs).
FROM python:3.13-slim
RUN useradd -u 10001 -r -s /usr/sbin/nologin prpl \
    && mkdir -p /app /srv/site \
    && chmod 0555 /app
COPY --chmod=0444 ide/web/proxy.py ide/web/proxy_config.py /app/
COPY site /srv/site
ENV PRPL_SITE_DIR=/srv/site \
    PRPL_API_UPSTREAM=http://vm-api:8081 \
    PRPL_WEB_HOST=0.0.0.0 \
    PRPL_WEB_PORT=8080 \
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1
USER 10001:10001
EXPOSE 8080
ENTRYPOINT ["python3", "/app/proxy.py"]
