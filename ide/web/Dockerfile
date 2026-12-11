# Hardened static PRPL Web IDE frontend (uid 10001, read-only rootfs).
FROM python:3.12-slim
RUN useradd -u 10001 -r -s /usr/sbin/nologin prpl
COPY site /srv/site
USER 10001:10001
EXPOSE 8080
ENTRYPOINT ["python3", "-m", "http.server", "8080", "--bind", "0.0.0.0", "--directory", "/srv/site"]
