#!/usr/bin/env bash
# Gera os pacotes Linux do open-turzx em dist/: .deb, .rpm, AppImage e .tar.gz.
#
# O binário é compilado num contêiner Ubuntu 22.04 (glibc 2.35) para rodar em
# qualquer distro dos últimos anos (Ubuntu 22.04+, Debian 12+, Fedora, Arch...).
# Precisa de podman ou docker. Na máquina (fora do contêiner) usa cargo-deb e
# cargo-generate-rpm (`cargo install cargo-deb cargo-generate-rpm`).
#
# Uso: packaging/build-linux.sh [--sem-conteiner]
#   --sem-conteiner  compila com o Rust da máquina (o binário exige a glibc dela).
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/open-turzx-empacotamento"
ALVO="$CACHE/target"
DIST="$RAIZ/dist"
VERSAO="$(sed -n 's/^version = "\(.*\)"/\1/p' "$RAIZ/Cargo.toml" | head -1)"
ARQ="x86_64"
mkdir -p "$CACHE" "$ALVO" "$DIST"
export CARGO_TARGET_DIR="$ALVO"

passo() { printf '\n\033[1;35m==> %s\033[0m\n' "$*"; }

# ── 1. Binário ──
if [[ "${1:-}" == "--sem-conteiner" ]]; then
    passo "Compilando com o Rust da máquina"
    cargo build --release -p open-turzx-gui --manifest-path "$RAIZ/Cargo.toml"
else
    CONTEINER="$(command -v podman || command -v docker || true)"
    [[ -n "$CONTEINER" ]] || { echo "instale podman ou docker (ou use --sem-conteiner)"; exit 1; }
    passo "Compilando no Ubuntu 22.04 (glibc 2.35) com $(basename "$CONTEINER")"
    mkdir -p "$CACHE/rustup" "$CACHE/cargo" "$CACHE/apt"
    "$CONTEINER" run --rm --security-opt label=disable \
        -v "$RAIZ":/src:ro -v "$ALVO":/target \
        -v "$CACHE/rustup":/root/.rustup -v "$CACHE/cargo":/root/.cargo \
        -v "$CACHE/apt":/var/cache/apt/archives \
        -e CARGO_TARGET_DIR=/target \
        docker.io/library/ubuntu:22.04 bash -euc '
            export DEBIAN_FRONTEND=noninteractive PATH=/root/.cargo/bin:$PATH
            apt-get update -qq && apt-get install -y -qq --no-install-recommends curl ca-certificates gcc libc6-dev >/dev/null
            command -v cargo >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path >/dev/null
            rustup update stable --no-self-update >/dev/null 2>&1 || true
            cd /src && cargo build --release --locked -p open-turzx-gui
        '
fi
BIN="$ALVO/release/open-turzx"
GLIBC="$(objdump -T "$BIN" 2>/dev/null | grep -oE 'GLIBC_[0-9.]+' | sort -V | tail -1 || true)"
echo "binário: $(du -h "$BIN" | cut -f1), exige ${GLIBC:-glibc ?}"

# ── 2. .deb e .rpm ──
passo "Gerando .deb"
cargo deb -p open-turzx-gui --no-build --no-strip --manifest-path "$RAIZ/Cargo.toml" -o "$DIST/"
passo "Gerando .rpm"
(cd "$RAIZ" && cargo generate-rpm -p crates/gui --target-dir "$ALVO" -o "$DIST/")

# ── 3. AppImage ──
passo "Gerando AppImage"
FERRAMENTA="$CACHE/appimagetool-$ARQ.AppImage"
if [[ ! -x "$FERRAMENTA" ]]; then
    curl -sSL -o "$FERRAMENTA" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARQ.AppImage"
    chmod +x "$FERRAMENTA"
fi
APPDIR="$CACHE/AppDir"
rm -rf "$APPDIR"
install -Dm755 "$BIN" "$APPDIR/usr/bin/open-turzx"
install -Dm644 "$RAIZ/packaging/linux/dev.rafi.openturzx.desktop" "$APPDIR/usr/share/applications/dev.rafi.openturzx.desktop"
install -Dm644 "$RAIZ/packaging/linux/dev.rafi.openturzx.metainfo.xml" "$APPDIR/usr/share/metainfo/dev.rafi.openturzx.appdata.xml"
install -Dm644 "$RAIZ/packaging/linux/icons/dev.rafi.openturzx-256.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/dev.rafi.openturzx.png"
install -Dm644 "$RAIZ/packaging/linux/60-open-turzx.rules" "$APPDIR/usr/share/open-turzx/60-open-turzx.rules"
cp "$APPDIR/usr/share/applications/dev.rafi.openturzx.desktop" "$APPDIR/"
cp "$RAIZ/packaging/linux/icons/dev.rafi.openturzx-256.png" "$APPDIR/dev.rafi.openturzx.png"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
AQUI="$(dirname "$(readlink -f "$0")")"
exec "$AQUI/usr/bin/open-turzx" "$@"
EOF
chmod +x "$APPDIR/AppRun"
# Extrai e roda: dispensa FUSE na máquina que gera o pacote.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARQ" "$FERRAMENTA" --no-appstream "$APPDIR" "$DIST/open-turzx-$VERSAO-$ARQ.AppImage" >/dev/null

# ── 4. .tar.gz (qualquer distro, com instalador) ──
passo "Gerando .tar.gz"
PASTA="$CACHE/open-turzx-$VERSAO-linux-$ARQ"
rm -rf "$PASTA"
mkdir -p "$PASTA"
cp "$BIN" "$PASTA/"
cp -r "$RAIZ/packaging/linux/icons" "$RAIZ/packaging/linux/dev.rafi.openturzx.desktop" \
      "$RAIZ/packaging/linux/dev.rafi.openturzx.metainfo.xml" "$RAIZ/packaging/linux/60-open-turzx.rules" \
      "$RAIZ/packaging/linux/instalar.sh" "$RAIZ/README.md" "$RAIZ/LICENSE" "$PASTA/"
tar -C "$CACHE" -czf "$DIST/open-turzx-$VERSAO-linux-$ARQ.tar.gz" "$(basename "$PASTA")"

passo "Pronto"
ls -lh "$DIST"
