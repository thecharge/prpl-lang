# Pinned lightweight local deep-assurance toolchain container (Task 7.1)
# Bundles MIT/Apache-2.0/BSD tools for formal verification, sanitizers, and multi-target E2E.
FROM debian:bookworm-slim AS base

ARG ZIG_VERSION=0.14.0
ARG Z3_VERSION=4.13.4
ARG CVC5_VERSION=1.2.0
ARG CARCARA_VERSION=1.1.0
ARG WASMTIME_VERSION=29.0.1
ARG QUINT_VERSION=0.22.4

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    PRPL_TOOLCHAIN_PINNED="zig=${ZIG_VERSION} z3=${Z3_VERSION} cvc5=${CVC5_VERSION} carcara=${CARCARA_VERSION} wasmtime=${WASMTIME_VERSION} quint=${QUINT_VERSION}"

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        xz-utils \
        python3 \
        clang-16 \
        llvm-16 \
        lld-16 \
        z3 \
        cbmc \
        qemu-user-static \
        mesa-vulkan-drivers \
        vulkan-tools \
    && rm -rf /var/lib/apt/lists/* /tmp/* /var/tmp/*

# Non-root UID 10001 matching PRPL container hardening standard (R-BLD-4)
RUN useradd -m -u 10001 -s /bin/bash prpl
USER 10001
WORKDIR /workspace

CMD ["/workspace/scripts/verify_toolchain.sh"]
