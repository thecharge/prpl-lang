# Pinned lightweight local deep-assurance toolchain container (Task 7.1)
# Bundles MIT/Apache-2.0/BSD tools for formal verification, sanitizers, mutation, and multi-target E2E.
FROM rust:1.93-slim AS carcara-builder

ARG CARCARA_REV=7043482ea0335e4146a13449e264299fbb904e8b

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        git \
        m4 \
        make \
        gcc \
        g++ \
    && cargo install --locked \
        --git https://github.com/ufmg-smite/carcara.git \
        --rev "${CARCARA_REV}" \
        --root /out \
    && rm -rf /var/lib/apt/lists/* /tmp/*

FROM ubuntu:24.04 AS alive2-builder

ARG ALIVE2_VERSION=v19.0

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        git \
        cmake \
        ninja-build \
        re2c \
        g++ \
        libz3-dev \
        zlib1g-dev \
    && git clone --depth 1 --branch "${ALIVE2_VERSION}" https://github.com/AliveToolkit/alive2.git /tmp/alive2 \
    && cmake -S /tmp/alive2 -B /tmp/alive2/build -G Ninja \
        -DCMAKE_BUILD_TYPE=Release \
        -DBUILD_TV=0 \
    && cmake --build /tmp/alive2/build --target alive -j"$(nproc)" \
    && mkdir -p /out/bin /out/lib \
    && install -m 0755 /tmp/alive2/build/alive /out/bin/alive \
    && ldd /out/bin/alive | awk '/libz3/ {print $3}' | xargs -r -I{} cp -L {} /out/lib/ \
    && rm -rf /var/lib/apt/lists/* /tmp/*

FROM ubuntu:24.04 AS base

ARG ZIG_VERSION=0.14.0
ARG Z3_VERSION=4.13.4
ARG CVC5_VERSION=1.5.0
ARG CARCARA_REV=7043482e
ARG WASMTIME_VERSION=29.0.1
ARG MULL_VERSION=0.35.0
ARG QUINT_VERSION=0.22.4

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    PATH="/opt/zig:/usr/local/bin:/usr/bin:/bin" \
    VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/lvp_icd.json" \
    PRPL_TOOLCHAIN_PINNED="zig=${ZIG_VERSION} z3=${Z3_VERSION} cvc5=${CVC5_VERSION} carcara=${CARCARA_REV} wasmtime=${WASMTIME_VERSION} mull=${MULL_VERSION} quint=${QUINT_VERSION}"

# Base OS packages + sanitizers + CBMC + QEMU + Lavapipe + Mull (zero leftover apt caches)
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        unzip \
        xz-utils \
        python3 \
        clang-16 \
        llvm-16 \
        lld-16 \
        cbmc \
        qemu-user-static \
        mesa-vulkan-drivers \
        vulkan-tools \
        nodejs \
        npm \
    && curl -fsSL "https://github.com/mull-project/mull/releases/download/${MULL_VERSION}/Mull-16-${MULL_VERSION}-LLVM-16.0.6-ubuntu-amd64-24.04.deb" -o /tmp/mull.deb \
    && apt-get install -y --no-install-recommends /tmp/mull.deb \
    && ln -sf /usr/bin/clang-16 /usr/local/bin/clang \
    && ln -sf /usr/bin/clang++-16 /usr/local/bin/clang++ \
    && ln -sf /usr/bin/qemu-aarch64-static /usr/local/bin/qemu-aarch64 \
    && ln -sf /usr/bin/qemu-riscv64-static /usr/local/bin/qemu-riscv64 \
    && ln -sf /usr/bin/mull-runner-16 /usr/local/bin/mull-runner \
    && rm -rf /var/lib/apt/lists/* /tmp/* /var/tmp/*

# Pinned standalone static binaries (MIT / BSD / Apache-2.0) + Quint
RUN curl -fsSL "https://ziglang.org/download/${ZIG_VERSION}/zig-linux-x86_64-${ZIG_VERSION}.tar.xz" -o /tmp/zig.tar.xz \
    && mkdir -p /opt/zig && tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1 \
    && curl -fsSL "https://github.com/Z3Prover/z3/releases/download/z3-${Z3_VERSION}/z3-${Z3_VERSION}-x64-glibc-2.35.zip" -o /tmp/z3.zip \
    && unzip -q /tmp/z3.zip -d /tmp/z3 && install -m 0755 /tmp/z3/*/bin/z3 /usr/local/bin/z3 \
    && curl -fsSL "https://github.com/cvc5/cvc5/releases/download/cvc5-${CVC5_VERSION}/cvc5-Linux-x86_64-static.zip" -o /tmp/cvc5.zip \
    && unzip -q /tmp/cvc5.zip -d /tmp/cvc5 && install -m 0755 /tmp/cvc5/*/bin/cvc5 /usr/local/bin/cvc5 \
    && curl -fsSL "https://github.com/bytecodealliance/wasmtime/releases/download/v${WASMTIME_VERSION}/wasmtime-v${WASMTIME_VERSION}-x86_64-linux.tar.xz" -o /tmp/wasmtime.tar.xz \
    && tar -xJf /tmp/wasmtime.tar.xz -C /tmp && install -m 0755 /tmp/wasmtime-v${WASMTIME_VERSION}-x86_64-linux/wasmtime /usr/local/bin/wasmtime \
    && npm install -g --no-audit --no-fund "@informalsystems/quint@${QUINT_VERSION}" \
    && npm cache clean --force \
    && rm -rf /tmp/* /var/tmp/* /root/.npm

# Apache-2.0 Carcara Alethe proof checker compiled from pinned revision
COPY --from=carcara-builder /out/bin/carcara /usr/local/bin/carcara

# MIT Alive2 IR refinement verifier compiled from pinned release
COPY --from=alive2-builder /out/bin/alive /usr/local/bin/alive
COPY --from=alive2-builder /out/lib/ /usr/local/lib/

# Install Clang-16 sanitizer runtimes + SPIR-V validator + Vulkan dev headers + JRE-17 (for Apalache `quint verify`), refresh ldconfig, create UID 10001
RUN apt-get update && apt-get install -y --no-install-recommends libclang-rt-16-dev spirv-tools libvulkan-dev openjdk-17-jre-headless \
    && rm -rf /var/lib/apt/lists/* /tmp/* /var/tmp/* \
    && /usr/sbin/ldconfig && /usr/sbin/useradd -m -u 10001 -s /bin/bash prpl

# Pre-install pinned Apache-2.0 Apalache 0.46.1 for offline `quint verify` as UID 10001
USER 10001
RUN mkdir -p /home/prpl/.quint/apalache-dist-0.46.1 \
    && curl -fsSL "https://github.com/apalache-mc/apalache/releases/download/v0.46.1/apalache-0.46.1.tgz" -o /tmp/apalache.tgz \
    && tar -xzf /tmp/apalache.tgz -C /home/prpl/.quint/apalache-dist-0.46.1 \
    && rm -f /tmp/apalache.tgz
RUN ln -sfn apalache-0.46.1 /home/prpl/.quint/apalache-dist-0.46.1/apalache
WORKDIR /workspace

CMD ["/workspace/scripts/verify_toolchain.sh"]
