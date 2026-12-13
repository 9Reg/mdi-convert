# The one build image for mdi-convert: VS Code's devcontainer, and scripts/cargo.sh (which Claude runs
# from the Mac, where there is no Rust). Modelled on ../fpx-convert/.devcontainer/Dockerfile and
# ../lumento-keep/.devcontainer/Dockerfile (copied, not shared: sibling repos are reference).
FROM mcr.microsoft.com/devcontainers/rust:1-bookworm

# poppler-utils (pdftotext, pdfinfo, pdftoppm) and qpdf: to inspect the PDFs mdi-convert writes,
# in development only; nothing here ships.
RUN apt-get update && apt-get install -y --no-install-recommends \
        poppler-utils \
        qpdf \
    && rm -rf /var/lib/apt/lists/*

# Zig doubles as the cross-linker for all three release targets (via cargo-zigbuild below): static
# musl for the NAS, and macOS (Zig ships libSystem stubs). Pinned for reproducible builds; bump
# deliberately. (../fpx-convert/.devcontainer/Dockerfile)
ARG ZIG_VERSION=0.13.0
RUN case "$(dpkg --print-architecture)" in \
        amd64) ZIG_ARCH=x86_64 ;; \
        arm64) ZIG_ARCH=aarch64 ;; \
        *) echo "unsupported host architecture for zig" >&2; exit 1 ;; \
    esac \
    && curl -fsSL -o /tmp/zig.tar.xz \
        "https://ziglang.org/download/${ZIG_VERSION}/zig-linux-${ZIG_ARCH}-${ZIG_VERSION}.tar.xz" \
    && mkdir -p /usr/local/zig \
    && tar -xJf /tmp/zig.tar.xz --strip-components=1 -C /usr/local/zig \
    && rm /tmp/zig.tar.xz \
    && ln -s /usr/local/zig/zig /usr/local/bin/zig

# ~/.claude owned by vscode before the named volume mounts there, so the volume inherits it.
RUN mkdir -p /home/vscode/.claude && chown -R vscode:vscode /home/vscode/.claude

USER vscode

# The toolchain of rust-toolchain.toml, installed into the image so no run downloads it.
# scripts/cargo.sh refuses to run if this channel and rust-toolchain.toml's disagree.
# Targets: Apple silicon macOS (RENEW) and static musl x86-64 / arm64 (ONE's NAS); rust-src as in
# rust-toolchain.toml.
ARG MDI_RUST=1.98.1
RUN rustup toolchain install "$MDI_RUST" --profile minimal \
        --component rustfmt --component clippy --component rust-src \
        --target aarch64-apple-darwin \
        --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl

# Pinned: it rewrites the final link command, so a new version can change what gets linked.
# Bump deliberately.
RUN cargo install --locked cargo-zigbuild@0.23.4
