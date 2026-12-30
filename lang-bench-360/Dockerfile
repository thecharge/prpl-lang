FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive
ENV PATH="/root/.cargo/bin:/root/.blood/bin:/opt/zig:/opt/c3:/opt/odin:/usr/local/bin:${PATH}"

# Core system tools, base C/C++ toolchains, perf/time/hyperfine, Python 3
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    gcc \
    g++ \
    clang \
    lld \
    llvm \
    cmake \
    git \
    curl \
    wget \
    ca-certificates \
    gnupg \
    lsb-release \
    software-properties-common \
    xz-utils \
    gzip \
    zstd \
    time \
    util-linux \
    python3 \
    python3-pip \
    jq \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Install hyperfine (latest release dynamically)
RUN set -eux; \
    HF_URL=$(curl -fsSL https://api.github.com/repos/sharkdp/hyperfine/releases/latest \
      | jq -r '.assets[] | select(.name | test("x86_64-unknown-linux-gnu\\.tar\\.gz$")) | .browser_download_url' | head -n1); \
    curl -fsSL "$HF_URL" -o /tmp/hyperfine.tar.gz; \
    tar -xzf /tmp/hyperfine.tar.gz -C /tmp; \
    cp /tmp/hyperfine-*/hyperfine /usr/local/bin/hyperfine; \
    rm -rf /tmp/hyperfine*

# Cache-busting key for dynamic upstream toolchain installs
ARG REFRESH_KEY=latest

# 0a. Latest upstream GCC (Ubuntu toolchain PPA: gcc-15 / gcc-14, with clean fallback)
RUN set -eux; \
    : "${REFRESH_KEY}"; \
    if add-apt-repository -y ppa:ubuntu-toolchain-r/test && apt-get update; then \
      for ver in 15 14; do \
        if apt-get install -y --no-install-recommends "gcc-${ver}" "g++-${ver}"; then \
          ln -sf "/usr/bin/gcc-${ver}" /usr/local/bin/gcc; \
          ln -sf "/usr/bin/g++-${ver}" /usr/local/bin/g++; \
          ln -sf "/usr/bin/gcc-ar-${ver}" /usr/local/bin/gcc-ar || true; \
          ln -sf "/usr/bin/gcc-nm-${ver}" /usr/local/bin/gcc-nm || true; \
          ln -sf "/usr/bin/gcc-ranlib-${ver}" /usr/local/bin/gcc-ranlib || true; \
          break; \
        fi; \
      done; \
    fi; \
    rm -rf /var/lib/apt/lists/*; \
    gcc --version

# 0b. Latest upstream Clang/LLVM (apt.llvm.org latest stable on noble, with clean fallback)
RUN set -eux; \
    : "${REFRESH_KEY}"; \
    LLVM_VER=$(curl -fsSL https://apt.llvm.org/llvm.sh | sed -n 's/^CURRENT_LLVM_STABLE=//p' | head -n1 || true); \
    LLVM_VER="${LLVM_VER:-21}"; \
    if curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key -o /etc/apt/trusted.gpg.d/apt.llvm.org.asc; then \
      for ver in "${LLVM_VER}" 21 20; do \
        printf 'deb https://apt.llvm.org/noble/ llvm-toolchain-noble-%s main\n' "$ver" > /etc/apt/sources.list.d/llvm.list; \
        if apt-get update && apt-get install -y --no-install-recommends "clang-${ver}" "lld-${ver}"; then \
          ln -sf "/usr/bin/clang-${ver}" /usr/local/bin/clang; \
          ln -sf "/usr/bin/clang++-${ver}" /usr/local/bin/clang++; \
          ln -sf "/usr/bin/lld-${ver}" /usr/local/bin/lld; \
          break; \
        fi; \
      done; \
    fi; \
    rm -rf /var/lib/apt/lists/*; \
    clang --version

# 1. Rust (latest stable via rustup)
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable --profile minimal

# 2. Zig (latest stable dynamically from ziglang.org/download/index.json)
RUN set -eux; \
    ZIG_URL=$(curl -fsSL https://ziglang.org/download/index.json \
      | python3 -c "import sys,json; d=json.load(sys.stdin); ver=[k for k in d.keys() if k!='master'][0]; print(d[ver]['x86_64-linux']['tarball'])"); \
    curl -fsSL "$ZIG_URL" -o /tmp/zig.tar.xz; \
    mkdir -p /opt/zig; \
    tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1; \
    rm -f /tmp/zig.tar.xz

# 3. C3 (latest release dynamically from c3lang/c3c)
RUN set -eux; \
    C3_URL=$(curl -fsSL https://api.github.com/repos/c3lang/c3c/releases/latest \
      | jq -r '.assets[] | select(.name == "c3-linux.tar.gz") | .browser_download_url' | head -n1); \
    curl -fsSL "$C3_URL" -o /tmp/c3.tar.gz; \
    mkdir -p /opt/c3; \
    tar -xzf /tmp/c3.tar.gz -C /opt/c3 --strip-components=1; \
    rm -f /tmp/c3.tar.gz

# 4. Odin (latest release dynamically from odin-lang/Odin)
RUN set -eux; \
    ODIN_URL=$(curl -fsSL https://api.github.com/repos/odin-lang/Odin/releases/latest \
      | jq -r '.assets[] | select(.name | test("odin-linux-amd64.*\\.tar\\.gz$")) | .browser_download_url' | head -n1); \
    curl -fsSL "$ODIN_URL" -o /tmp/odin.tar.gz; \
    mkdir -p /opt/odin; \
    tar -xzf /tmp/odin.tar.gz -C /opt/odin --strip-components=1; \
    rm -f /tmp/odin.tar.gz

# 5. Blood (latest release dynamically from anomalyco/blood)
RUN set -eux; \
    BLOOD_URL=$(curl -fsSL https://api.github.com/repos/anomalyco/blood/releases/latest \
      | jq -r '.assets[] | select(.name | test("linux-x86_64\\.tar\\.gz$")) | .browser_download_url' | head -n1); \
    curl -fsSL "$BLOOD_URL" -o /tmp/blood.tar.gz; \
    mkdir -p /root/.blood/bin /opt/blood; \
    tar -xzf /tmp/blood.tar.gz -C /opt/blood; \
    find /opt/blood -maxdepth 3 -type f -executable -name 'blood*' -exec ln -sf {} /root/.blood/bin/ \; ; \
    rm -f /tmp/blood.tar.gz

# PRPL mounts read-only from the candidate build at runtime.
WORKDIR /bench
CMD ["/bin/bash"]
