#!/usr/bin/env bash
# Compila releases y las deja en dist/. No publica ni crea tags.
set -euo pipefail

cd "$(dirname "$0")/.."

VERSION="$(tr -d '[:space:]' < VERSION)"
TARGETS=("$@")
if [ ${#TARGETS[@]} -eq 0 ]; then
    TARGETS=("$(rustc -vV | awk '/^host:/ {print $2}')")
fi

mkdir -p dist

for target in "${TARGETS[@]}"; do
    if ! rustup target list --installed | grep -qx "$target"; then
        echo "target no instalado: $target (rustup target add $target)" >&2
        exit 1
    fi
    echo "compilando $target"
    cargo build --release --target "$target"
    bin="target/$target/release/anonimizador"
    if [[ "$target" == *windows* ]]; then
        bin="${bin}.exe"
        destino="dist/anonimizador-${VERSION}-${target}.exe"
    else
        destino="dist/anonimizador-${VERSION}-${target}"
    fi
    cp "$bin" "$destino"
    echo "  -> $destino"
done

echo "releases en dist/"
