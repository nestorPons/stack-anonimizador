#!/usr/bin/env bash
# Actualiza el binario desde la última release de GitHub.
#
# - No toca config.toml ni reinicia servicios.
# - Verifica el SHA-256 publicado junto al binario.
# - Guarda una copia del binario anterior y hace rollback si el nuevo no
#   arranca y responde en /health.
#
# Variables opcionales:
#   ANONIMIZADOR_REPO   repositorio (por defecto nestorPons/stack-anonimizador)
#   ANONIMIZADOR_DIR    directorio de instalación (por defecto ~/.local/bin)
set -euo pipefail

REPO="${ANONIMIZADOR_REPO:-nestorPons/stack-anonimizador}"
INSTALL_DIR="${ANONIMIZADOR_DIR:-$HOME/.local/bin}"
BIN="$INSTALL_DIR/anonimizador"

info() { printf '%s\n' "$*" >&2; }
die() { info "error: $*"; exit 1; }

command -v curl >/dev/null 2>&1 || die "se necesita curl"
command -v sha256sum >/dev/null 2>&1 || die "se necesita sha256sum"

os="$(uname -s)"
arch="$(uname -m)"
ext=""
case "$os:$arch" in
    Linux:x86_64)              target="x86_64-unknown-linux-musl" ;;
    Linux:aarch64|Linux:arm64) target="aarch64-unknown-linux-musl" ;;
    Darwin:x86_64)             target="x86_64-apple-darwin" ;;
    Darwin:arm64)              target="aarch64-apple-darwin" ;;
    MINGW*:x86_64|MSYS*:x86_64|CYGWIN*:x86_64)
        target="x86_64-pc-windows-msvc"
        ext=".exe"
        ;;
    *) die "plataforma no soportada: $os $arch" ;;
esac

json="$(curl -fsSL -H 'Accept: application/vnd.github+json' \
    "https://api.github.com/repos/$REPO/releases/latest")" \
    || die "no se pudo consultar la última release de $REPO"

tag="$(printf '%s' "$json" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
    | head -n1)"
[ -n "$tag" ] || die "la última release no tiene tag"
version="${tag#v}"

asset="anonimizador-${version}-${target}${ext}"
base="https://github.com/$REPO/releases/download/$tag"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

info "última release: $tag ($asset)"
curl -fsSL -o "$tmp/$asset" "$base/$asset" \
    || die "no se pudo descargar $asset"
curl -fsSL -o "$tmp/$asset.sha256" "$base/$asset.sha256" \
    || die "la release no publica $asset.sha256"

( cd "$tmp" && sha256sum -c "$asset.sha256" >/dev/null ) \
    || die "el SHA-256 no coincide"
chmod +x "$tmp/$asset"

nueva="$("$tmp/$asset" --version 2>/dev/null | awk '{print $2}')" \
    || die "el binario descargado no se puede ejecutar"
[ "$nueva" = "$version" ] \
    || die "el binario descargado dice '$nueva' y la release '$version'"

# Comprobación de arranque real: configuración temporal en un puerto libre y
# sondeo de /health. Si no arranca, no se instala.
arranca_ok() {
    local bin="$1" intento puerto cfg pid
    for intento in 1 2 3; do
        puerto=$(( (RANDOM % 20000) + 20000 ))
        cfg="$(mktemp)"
        printf '[servidor]\npuerto = %s\nupstream = "http://127.0.0.1:9"\n' "$puerto" > "$cfg"
        "$bin" --config "$cfg" >/dev/null 2>&1 &
        pid=$!
        for _ in $(seq 1 40); do
            if curl -fsS "http://127.0.0.1:$puerto/health" >/dev/null 2>&1; then
                kill "$pid" 2>/dev/null || true
                wait "$pid" 2>/dev/null || true
                rm -f "$cfg"
                return 0
            fi
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
        done
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        rm -f "$cfg"
    done
    return 1
}

arranca_ok "$tmp/$asset" || die "el binario descargado no arranca"

mkdir -p "$INSTALL_DIR"
if [ -f "$BIN" ]; then
    anterior="$("$BIN" --version 2>/dev/null | awk '{print $2}' || true)"
    cp -p "$BIN" "$BIN.bak"
    info "copia de seguridad: $BIN.bak (versión ${anterior:-desconocida})"
fi

install -m 0755 "$tmp/$asset" "$BIN"

if ! arranca_ok "$BIN"; then
    if [ -f "$BIN.bak" ]; then
        mv -f "$BIN.bak" "$BIN"
        info "rollback aplicado: se restauró el binario anterior"
    fi
    die "la actualización falló y se revirtió"
fi

info "actualizado a $version en $BIN"
info "reinicia el proceso para aplicar la versión nueva"
