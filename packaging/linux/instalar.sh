#!/usr/bin/env bash
# Instala o open-turzx a partir do .tar.gz.
#
#   ./instalar.sh              só para o seu usuário (~/.local), sem sudo
#   sudo ./instalar.sh         para todos (/usr/local) e com a regra udev
#   ./instalar.sh --remover    desfaz (use sudo se instalou com sudo)
set -euo pipefail
AQUI="$(cd "$(dirname "$0")" && pwd)"

if [[ $EUID -eq 0 ]]; then
    PREFIXO=/usr/local
    REGRAS=/etc/udev/rules.d
else
    PREFIXO="$HOME/.local"
    REGRAS=""
fi
ID=dev.rafi.openturzx
ARQUIVOS=(
    "$PREFIXO/bin/open-turzx"
    "$PREFIXO/share/applications/$ID.desktop"
    "$PREFIXO/share/metainfo/$ID.metainfo.xml"
    "$PREFIXO/share/icons/hicolor/scalable/apps/$ID.svg"
)
for t in 32 48 64 128 256 512; do ARQUIVOS+=("$PREFIXO/share/icons/hicolor/${t}x${t}/apps/$ID.png"); done

atualizar_caches() {
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIXO/share/applications" || true
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -qtf "$PREFIXO/share/icons/hicolor" || true
}

if [[ "${1:-}" == "--remover" ]]; then
    rm -f "${ARQUIVOS[@]}"
    [[ -n "$REGRAS" ]] && rm -f "$REGRAS/60-open-turzx.rules" && udevadm control --reload-rules || true
    atualizar_caches
    echo "open-turzx removido de $PREFIXO."
    exit 0
fi

install -Dm755 "$AQUI/open-turzx" "$PREFIXO/bin/open-turzx"
install -Dm644 "$AQUI/$ID.desktop" "$PREFIXO/share/applications/$ID.desktop"
install -Dm644 "$AQUI/$ID.metainfo.xml" "$PREFIXO/share/metainfo/$ID.metainfo.xml"
install -Dm644 "$AQUI/icons/$ID.svg" "$PREFIXO/share/icons/hicolor/scalable/apps/$ID.svg"
for t in 32 48 64 128 256 512; do
    install -Dm644 "$AQUI/icons/$ID-$t.png" "$PREFIXO/share/icons/hicolor/${t}x${t}/apps/$ID.png"
done
atualizar_caches
echo "open-turzx instalado em $PREFIXO."

if [[ -n "$REGRAS" ]]; then
    install -Dm644 "$AQUI/60-open-turzx.rules" "$REGRAS/60-open-turzx.rules"
    udevadm control --reload-rules && udevadm trigger --subsystem-match=tty || true
    echo "Regra udev instalada: o display funciona sem grupo dialout."
else
    echo
    echo "Para acessar o display sem entrar no grupo dialout/uucp, instale a regra udev:"
    echo "  sudo install -Dm644 '$AQUI/60-open-turzx.rules' /etc/udev/rules.d/60-open-turzx.rules"
    echo "  sudo udevadm control --reload-rules && sudo udevadm trigger --subsystem-match=tty"
fi
[[ ":$PATH:" == *":$PREFIXO/bin:"* ]] || echo "Obs.: $PREFIXO/bin não está no PATH; o atalho do menu funciona mesmo assim."
