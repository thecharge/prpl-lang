# PRPL web IDE service: the editor, and a proxy to the VM service.
ARG NODE_IMAGE=node:22-slim
ARG PYTHON_IMAGE=python:3.13-slim

FROM ${NODE_IMAGE} AS vendor
WORKDIR /build
COPY ide/web/package.json ide/web/package-lock.json ide/web/copy-vendor.mjs ./
RUN npm ci --no-audit --no-fund && node copy-vendor.mjs

FROM ${PYTHON_IMAGE}
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /app
COPY ide/web/requirements.txt /tmp/requirements.txt
RUN python3 -m pip install --no-cache-dir --root-user-action=ignore -r /tmp/requirements.txt
COPY ide/web/server.py /app/server.py
COPY ide/web/static/ /app/static/
COPY --from=vendor /build/static/vendor /app/static/vendor
USER 10001:10001
EXPOSE 8080
HEALTHCHECK --interval=5s --timeout=3s --retries=10 \
    CMD ["python3", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8080/')"]
CMD ["python3", "/app/server.py"]
