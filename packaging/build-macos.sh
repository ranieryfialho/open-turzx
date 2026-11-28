#!/usr/bin/env bash
# Gera o open-turzx.app e o .dmg universal (Apple Silicon + Intel) em dist/.
# Roda no macOS (usa lipo, sips, iconutil, codesign e hdiutil, que vêm com o sistema).
#
# Sem conta de desenvolvedor Apple, o app sai com assinatura ad-hoc (não notarizado):
# na primeira abertura, clique com o botão direito no app → Abrir.
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
VERSAO="$(sed -n 's/^version = "\(.*\)"/\1/p' "$RAIZ/Cargo.toml" | head -1)"
ALVO="${CARGO_TARGET_DIR:-$RAIZ/target}"
DIST="$RAIZ/dist"
TRABALHO="$(mktemp -d)"
trap 'rm -rf "$TRABALHO"' EXIT
mkdir -p "$DIST"

passo() { printf '\n\033[1;35m==> %s\033[0m\n' "$*"; }

passo "Compilando para Apple Silicon e Intel"
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked -p open-turzx-gui --target "$t" --manifest-path "$RAIZ/Cargo.toml"
done

passo "Montando open-turzx.app"
APP="$TRABALHO/open-turzx.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/open-turzx" \
    "$ALVO/aarch64-apple-darwin/release/open-turzx" "$ALVO/x86_64-apple-darwin/release/open-turzx"

# Ícone: iconset a partir do PNG de 512 px.
ICONES="$TRABALHO/open-turzx.iconset"
mkdir -p "$ICONES"
ORIGEM="$RAIZ/packaging/linux/icons/dev.rafi.openturzx-512.png"
for t in 16 32 128 256 512; do
    sips -z $t $t "$ORIGEM" --out "$ICONES/icon_${t}x${t}.png" >/dev/null
    dobro=$((t * 2))
    [[ $dobro -le 512 ]] && sips -z $dobro $dobro "$ORIGEM" --out "$ICONES/icon_${t}x${t}@2x.png" >/dev/null
done
iconutil -c icns "$ICONES" -o "$APP/Contents/Resources/open-turzx.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>open-turzx</string>
    <key>CFBundleDisplayName</key><string>open-turzx</string>
    <key>CFBundleIdentifier</key><string>dev.rafi.openturzx</string>
    <key>CFBundleExecutable</key><string>open-turzx</string>
    <key>CFBundleIconFile</key><string>open-turzx</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSAO</string>
    <key>CFBundleVersion</key><string>$VERSAO</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>GPL-3.0-or-later</string>
</dict>
</plist>
EOF

# Assinatura ad-hoc: o Apple Silicon não roda binário sem nenhuma assinatura.
codesign --force --deep --sign - "$APP"

passo "Gerando o .dmg"
VOLUME="$TRABALHO/volume"
mkdir -p "$VOLUME"
cp -R "$APP" "$VOLUME/"
ln -s /Applications "$VOLUME/Applications"
hdiutil create -quiet -volname "open-turzx" -srcfolder "$VOLUME" -ov -format UDZO \
    "$DIST/open-turzx-$VERSAO-macos-universal.dmg"

passo "Pronto"
ls -lh "$DIST"/*.dmg
