# syntax=docker/dockerfile:1

# Debian trixie (13) is required: its nsis 3.11 ships Include/Win/RestartManager.nsh,
# which Tauri's NSIS installer template includes. Older distros (bookworm's nsis 3.08)
# fail the Windows bundle with "!include: could not find".
FROM node:22-trixie-slim AS toolchain

ARG DEBIAN_FRONTEND=noninteractive
ARG RUSTUP_HOME=/usr/local/rustup
ARG CARGO_HOME=/usr/local/cargo

ENV RUSTUP_HOME=${RUSTUP_HOME} \
    CARGO_HOME=${CARGO_HOME} \
    PATH=/usr/local/cargo/bin:${PATH} \
    APPIMAGE_EXTRACT_AND_RUN=1 \
    XDG_DATA_HOME=/app/.appdata \
    XWIN_CACHE_DIR=/var/cache/cargo-xwin \
    XWIN_ACCEPT_LICENSE=1

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    clang \
    lld \
    llvm \
    curl \
    unzip \
    util-linux \
    ca-certificates \
    file \
    libssl-dev \
    libwebkit2gtk-4.1-dev \
    libgtk-3-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    libxdo-dev \
    patchelf \
    nsis \
    && rm -rf /var/lib/apt/lists/*

# tauri-build compiles the Windows resource file with llvm-rc; Debian only
# ships the versioned binary, so expose an unversioned llvm-rc on PATH.
RUN set -eux; \
    if ! command -v llvm-rc >/dev/null 2>&1; then \
      rc="$(find /usr/lib/llvm-* -maxdepth 2 -name 'llvm-rc' -type f 2>/dev/null | head -n1)"; \
      if [ -z "${rc}" ]; then \
        rc="$(find /usr/bin -maxdepth 1 -name 'llvm-rc-*' -type f 2>/dev/null | head -n1)"; \
      fi; \
      if [ -z "${rc}" ]; then \
        echo "ERROR: llvm-rc not found; install the llvm package" >&2; \
        exit 1; \
      fi; \
      ln -sf "${rc}" /usr/local/bin/llvm-rc; \
    fi; \
    command -v llvm-rc

# Tauri's NSIS template includes Win/RestartManager.nsh, MUI2.nsh, nsDialogs and
# System plugins, and the lzma stubs. Verify the distro NSIS provides them.
RUN set -eux; \
    for f in \
      /usr/share/nsis/Include/MUI2.nsh \
      /usr/share/nsis/Include/FileFunc.nsh \
      /usr/share/nsis/Include/x64.nsh \
      /usr/share/nsis/Include/nsDialogs.nsh \
      /usr/share/nsis/Include/WinMessages.nsh \
      /usr/share/nsis/Include/WordFunc.nsh \
      /usr/share/nsis/Include/StrFunc.nsh \
      /usr/share/nsis/Include/MultiUser.nsh \
      /usr/share/nsis/Include/Win/COM.nsh \
      /usr/share/nsis/Include/Win/Propkey.nsh \
      /usr/share/nsis/Include/Win/RestartManager.nsh \
      /usr/share/nsis/Plugins/x86-unicode/nsDialogs.dll \
      /usr/share/nsis/Plugins/x86-unicode/System.dll \
      /usr/share/nsis/Plugins/x86-unicode/NSISdl.dll \
      /usr/share/nsis/Stubs/lzma-x86-unicode \
      /usr/share/nsis/Stubs/lzma_solid-x86-unicode \
    ; do \
      if [ ! -e "$f" ]; then echo "ERROR: missing NSIS file: $f" >&2; exit 1; fi; \
    done; \
    command -v makensis

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y \
    --default-toolchain stable --profile minimal \
    && rustup component add rustfmt clippy llvm-tools \
    && rustup target add x86_64-pc-windows-msvc

# Prebuilt cargo-xwin (compiling it from source takes several minutes).
# The checksum below is specific to CARGO_XWIN_VERSION; update it when bumping.
ARG CARGO_XWIN_VERSION=0.23.1
RUN set -eux; \
    url="https://github.com/rust-cross/cargo-xwin/releases/download/v${CARGO_XWIN_VERSION}/cargo-xwin-v${CARGO_XWIN_VERSION}.x86_64-unknown-linux-musl.tar.gz"; \
    curl --proto '=https' --tlsv1.2 -fsSL -o /tmp/cargo-xwin.tar.gz "$url"; \
    echo "c492c6dfb7e5ac0eee586b796e0fc950ba13077e7f0bbb046f445d71790d5360  /tmp/cargo-xwin.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/cargo-xwin.tar.gz -C /usr/local/cargo/bin cargo-xwin; \
    chmod +x /usr/local/cargo/bin/cargo-xwin; \
    rm -f /tmp/cargo-xwin.tar.gz; \
    cargo xwin --version

WORKDIR /app

FROM toolchain AS sidecars
COPY scripts/fetch-rclone.sh /tmp/fetch-rclone.sh
RUN bash /tmp/fetch-rclone.sh

FROM toolchain AS deps
COPY package*.json ./
RUN --mount=type=cache,id=npm,target=/root/.npm \
    npm install --no-audit --no-fund --prefer-online

FROM deps AS source
COPY . .

# tauri-build copies bundle.externalBin next to the compiled binary on every
# cargo invocation, so both rclone sidecars must be present for the target
# triples that get compiled (linux for check, windows for the cross build).
FROM source AS with-sidecars
COPY --from=sidecars /app/src-tauri/binaries/ /app/src-tauri/binaries/

# tauri::generate_context!() reads frontendDist at compile time, so the
# frontend has to be built before cargo touches the lib crate.
FROM with-sidecars AS check
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=cargo-target-check,target=/app/src-tauri/target \
    bash -c "npm run build && npm run check && npm run test && bash scripts/check-version.sh && cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test"

FROM with-sidecars AS dev
RUN npm run build
CMD ["npm", "run", "dev", "--", "--host", "0.0.0.0"]

FROM with-sidecars AS release-build
# Refuse to produce installers whose names/metadata disagree with the changelog.
RUN bash scripts/check-version.sh
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=cargo-target,target=/app/src-tauri/target \
    bash -c "rm -rf src-tauri/target/release/bundle && npx tauri build && bash scripts/collect-artifacts.sh linux"
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=cargo-target,target=/app/src-tauri/target \
    --mount=type=cache,id=cargo-xwin,target=/var/cache/cargo-xwin \
    bash -c "rm -rf src-tauri/target/x86_64-pc-windows-msvc/release/bundle && npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc && bash scripts/collect-artifacts.sh windows"

FROM scratch AS release
COPY --from=release-build /app/release/ /
