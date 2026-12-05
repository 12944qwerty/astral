ARG LLVM_VERSION=21
ARG LLVM_KEY_FINGERPRINT=6084F3CF814B57C1CF12EFD515CF4D18AF4F7421
ARG ANDROID_TOOLS=17093898
ARG ANDROID_TOOLS_SHA256=c71a5ad028f8cd0ed744b0876beb0007f93d082a7ba3e215685bb2b6420da9d3
ARG ANDROID_PLATFORM=android-37.0
ARG ANDROID_NDK=27.3.13750724
ARG ANDROID_BUILD_TOOLS=37.0.0
ARG ANDROID_CMAKE=3.22.1
ARG LSPATCH_VERSION=v1.2
ARG LSPATCH_JAR=lspatch-v1.2-487-release.jar
ARG LSPATCH_SHA256=d238fdc414d121b7fa454d8b4ccf420df3a8c97d563761861ff92bd9c5da2165
ARG NODE_VERSION=22.23.5
ARG NODE_SHA256=cdeb8670a0c81f51b4dc4ac61919f9b1ad917b304bf8221eb939570663d240f8

FROM ubuntu:24.04 AS base

ARG NODE_VERSION
ARG NODE_SHA256


ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:${PATH}

RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl gnupg git jq zip unzip xz-utils make build-essential pkg-config \
        fakeroot perl python3 python3-venv mold \
    && rm -rf /var/lib/apt/lists/* \
    && git config --system --add safe.directory '*'

RUN curl --fail --silent --show-error --location https://sh.rustup.rs -o /tmp/rustup.sh \
    && sh /tmp/rustup.sh -y --no-modify-path --profile minimal --default-toolchain stable \
    && rustup component add clippy rustfmt \
    && chmod -R a+rwX /opt/rustup /opt/cargo \
    && rm /tmp/rustup.sh

RUN curl --fail --silent --show-error --location \
        "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" -o /tmp/node.tar.xz \
    && echo "${NODE_SHA256}  /tmp/node.tar.xz" | sha256sum -c - \
    && tar -xJf /tmp/node.tar.xz -C /usr/local --strip-components=1 \
    && rm /tmp/node.tar.xz

FROM base AS ios

ARG LLVM_VERSION
ARG LLVM_KEY_FINGERPRINT

ENV IOS_TOOLCHAIN=/opt/ios-toolchain \
    PATH=/opt/ios-toolchain/ldid/bin:${PATH}

RUN rustup target add aarch64-apple-ios && chmod -R a+rwX /opt/rustup

RUN curl --fail --silent --show-error --location https://apt.llvm.org/llvm-snapshot.gpg.key -o /tmp/llvm.asc \
    && gpg --show-keys --with-colons /tmp/llvm.asc | grep -q "^fpr:::::::::${LLVM_KEY_FINGERPRINT}:$" \
    && install -m 0644 /tmp/llvm.asc /etc/apt/trusted.gpg.d/apt.llvm.org.asc \
    && echo "deb http://apt.llvm.org/noble/ llvm-toolchain-noble-${LLVM_VERSION} main" > /etc/apt/sources.list.d/llvm.list \
    && apt-get update -qq \
    && apt-get install -y --no-install-recommends "clang-${LLVM_VERSION}" "lld-${LLVM_VERSION}" "llvm-${LLVM_VERSION}" \
    && rm -rf /var/lib/apt/lists/* /tmp/llvm.asc

COPY ios-toolchain /opt/ios-toolchain

FROM base AS android

ARG ANDROID_TOOLS
ARG ANDROID_TOOLS_SHA256
ARG ANDROID_PLATFORM
ARG ANDROID_NDK
ARG ANDROID_BUILD_TOOLS
ARG ANDROID_CMAKE
ARG LSPATCH_VERSION
ARG LSPATCH_JAR
ARG LSPATCH_SHA256

ENV JAVA_HOME=/usr/lib/jvm/java-21-openjdk-amd64 \
    ANDROID_HOME=/opt/android-sdk \
    ANDROID_SDK_ROOT=/opt/android-sdk \
    ANDROID_NDK_HOME=/opt/android-sdk/ndk/${ANDROID_NDK} \
    ANDROID_NDK_LATEST_HOME=/opt/android-sdk/ndk/${ANDROID_NDK} \
    LSPATCH_PATH=/opt/lspatch/lspatch.jar \
    ASTRAL_TOOLS_CACHE=/opt/astral-tools \
    PATH=/opt/android-sdk/cmdline-tools/latest/bin:/opt/android-sdk/platform-tools:${PATH}

RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends openjdk-21-jdk-headless \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add aarch64-linux-android x86_64-linux-android \
    && chmod -R a+rwX /opt/rustup

RUN curl --fail --silent --show-error --location \
        "https://dl.google.com/android/repository/commandlinetools-linux-${ANDROID_TOOLS}_latest.zip" -o /tmp/tools.zip \
    && echo "${ANDROID_TOOLS_SHA256}  /tmp/tools.zip" | sha256sum -c - \
    && mkdir -p /opt/android-sdk/cmdline-tools \
    && unzip -q /tmp/tools.zip -d /opt/android-sdk/cmdline-tools \
    && mv /opt/android-sdk/cmdline-tools/cmdline-tools /opt/android-sdk/cmdline-tools/latest \
    && rm /tmp/tools.zip \
    && yes | sdkmanager --sdk_root=/opt/android-sdk --licenses > /dev/null \
    && sdkmanager --sdk_root=/opt/android-sdk \
        "platforms;${ANDROID_PLATFORM}" "ndk;${ANDROID_NDK}" "cmake;${ANDROID_CMAKE}" \
        "build-tools;${ANDROID_BUILD_TOOLS}" "platform-tools" > /dev/null \
    && ln -s "${ANDROID_PLATFORM}" /opt/android-sdk/platforms/android-37

RUN mkdir -p /opt/lspatch \
    && curl --fail --silent --show-error --location \
        "https://github.com/JingMatrix/LSPatch/releases/download/${LSPATCH_VERSION}/${LSPATCH_JAR}" -o "${LSPATCH_PATH}" \
    && echo "${LSPATCH_SHA256}  ${LSPATCH_PATH}" | sha256sum -c -

COPY astral-tools /opt/astral-tools
RUN chmod -R a+rwX /opt/astral-tools

FROM base AS lint

ARG STYLUA_VERSION=2.6.0
ARG TAPLO_VERSION=0.10.0
ARG LUALS_VERSION=3.19.2
ARG YAMLFMT_VERSION=0.21.0
ARG ACTIONLINT_VERSION=1.7.12
ARG HAKARI_VERSION=0.9.39

ENV PATH=/opt/lint/bin:/opt/lint/python/bin:${PATH}

RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends clang libclang-rt-dev libsqlite3-dev libssl-dev \
    && rm -rf /var/lib/apt/lists/*

RUN mkdir -p /opt/lint/bin /opt/lint/luals \
    && python3 -m venv /opt/lint/python \
    && /opt/lint/python/bin/pip install --quiet clang-format==23.1.5 zizmor==1.33.1 \
    && curl --fail --silent --show-error --location "https://github.com/JohnnyMorganz/StyLua/releases/download/v${STYLUA_VERSION}/stylua-linux-x86_64.zip" -o /tmp/stylua.zip \
    && unzip -q /tmp/stylua.zip -d /opt/lint/bin && rm /tmp/stylua.zip \
    && curl --fail --silent --show-error --location "https://github.com/tamasfe/taplo/releases/download/${TAPLO_VERSION}/taplo-linux-x86_64.gz" | gunzip > /opt/lint/bin/taplo \
    && curl --fail --silent --show-error --location "https://github.com/LuaLS/lua-language-server/releases/download/${LUALS_VERSION}/lua-language-server-${LUALS_VERSION}-linux-x64.tar.gz" | tar -xz -C /opt/lint/luals \
    && ln -s /opt/lint/luals/bin/lua-language-server /opt/lint/bin/lua-language-server \
    && curl --fail --silent --show-error --location "https://github.com/google/yamlfmt/releases/download/v${YAMLFMT_VERSION}/yamlfmt_${YAMLFMT_VERSION}_Linux_x86_64.tar.gz" | tar -xz -C /opt/lint/bin yamlfmt \
    && curl --fail --silent --show-error --location "https://github.com/rhysd/actionlint/releases/download/v${ACTIONLINT_VERSION}/actionlint_${ACTIONLINT_VERSION}_linux_amd64.tar.gz" | tar -xz -C /opt/lint/bin actionlint \
    && chmod +x /opt/lint/bin/* \
    && cargo install --locked --root /opt/cargo cargo-hakari --version "${HAKARI_VERSION}" \
    && rm -rf /opt/cargo/registry \
    && chmod -R a+rwX /opt/lint /opt/cargo /opt/rustup
