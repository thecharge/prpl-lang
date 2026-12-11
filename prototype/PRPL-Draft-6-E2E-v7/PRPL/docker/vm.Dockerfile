# PRPL VM service: the unchanged VM, the Z3 prover, the HTTP API, and the language server.
ARG PYTHON_IMAGE=python:3.13-slim
FROM ${PYTHON_IMAGE}
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PRPL_HOME=/app PRPL_WORKSPACES=/workspaces
WORKDIR /app
COPY ide/vm-api/requirements.txt /tmp/requirements.txt
RUN python3 -m pip install --no-cache-dir --root-user-action=ignore -r /tmp/requirements.txt
COPY vm/ /app/vm/
COPY book/ /app/book/
COPY examples/ /app/examples/
COPY ide/vm-api/server.py /app/ide/vm-api/server.py
COPY PRPL-Syntax.md llms.txt SPEC.md BACKLOG.md prpl.gbnf /app/
RUN mkdir -p /workspaces && chown 10001:10001 /workspaces
USER 10001:10001
EXPOSE 8700
HEALTHCHECK --interval=5s --timeout=3s --retries=10 \
    CMD ["python3", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8700/api/health')"]
CMD ["python3", "/app/ide/vm-api/server.py"]
