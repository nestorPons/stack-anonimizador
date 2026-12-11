#!/usr/bin/env bash
# Descarga el modelo NER local (BERT español fp32, Apache-2.0) y su tokenizer.
#
# fp32 es ~2,5x más rápido que el cuantizado con tract en CPU.
#
# No forma parte del binario: se guarda en el directorio de datos del usuario.
# Uso:
#   scripts/descargar-modelo-ner.sh [directorio]
set -euo pipefail

REPO="SantiMB/bert-spanish-cased-ner-onnx"
DESTINO="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/stack-anonimizador/ner}"

MODELO_SHA="64c6bcfd600be8729627115dfe11577175dd365b936405ce9d4bed73547d9c0f"
TOKENIZER_SHA="940979b2512751ee756f62ab1fdcc63779384c8a8be29a2a8fa94d2f0c005c98"
CONFIG_SHA="bf612ccd796828ed48cb9b389b8c87f4024c41c73a47a6491cc1384e039d48a4"

info() { printf '%s\n' "$*" >&2; }
die() { info "error: $*"; exit 1; }

command -v curl >/dev/null 2>&1 || die "se necesita curl"
command -v sha256sum >/dev/null 2>&1 || die "se necesita sha256sum"

mkdir -p "$DESTINO"

descargar() {
    local nombre="$1" ruta="$2" esperado="$3"
    local destino="$DESTINO/$nombre"
    if [ -f "$destino" ] && [ "$(sha256sum "$destino" | cut -d' ' -f1)" = "$esperado" ]; then
        info "ya existe y coincide: $destino"
        return
    fi
    info "descargando $nombre"
    curl -fL --http1.1 --retry 5 --retry-all-errors \
        -o "$destino.part" "https://huggingface.co/$REPO/resolve/main/$ruta" \
        || die "no se pudo descargar $nombre"
    local real
    real="$(sha256sum "$destino.part" | cut -d' ' -f1)"
    [ "$real" = "$esperado" ] || die "hash incorrecto para $nombre"
    mv "$destino.part" "$destino"
}

descargar "modelo.onnx" "onnx/model.onnx" "$MODELO_SHA"
descargar "tokenizer.json" "tokenizer.json" "$TOKENIZER_SHA"
descargar "config.json" "config.json" "$CONFIG_SHA"

cat <<EOF

Modelo listo en: $DESTINO

Añade esto a tu config.toml y compila con --features ner:

[ner]
activo = true
modelo = "$DESTINO/modelo.onnx"
tokenizer = "$DESTINO/tokenizer.json"
configuracion = "$DESTINO/config.json"
umbral = 0.5
max_tokens = 128
etiquetas = ["PER"]

EOF
