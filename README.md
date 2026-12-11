# stack-anonimizador

Proxy HTTP local que se interpone entre un harness de agente y la API de un
LLM. Anonimiza los datos personales **antes** de que salgan hacia el modelo y
los restaura **antes** de que el harness vea la respuesta.

- Escucha solo en `127.0.0.1`.
- Sin estado persistente: las equivalencias viven en memoria y expiran por TTL.
- Fallo cerrado: si no puede anonimizar con certeza, no reenvía nada.
- Soporta Anthropic Messages API y API compatible con OpenAI, con streaming SSE.

## Instalación

Requisitos para compilar: Rust estable.

```bash
cargo build --release
```

El binario queda en `target/release/anonimizador`.

Para una compilación estática en Linux x86_64:

```bash
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

Comprueba la versión con:

```bash
anonimizador --version
```

## Actualización

`actualizar.sh` descarga la última release de GitHub, verifica su SHA-256, se
asegura de que el binario arranca y responde en `/health`, guarda una copia del
anterior y revierte si algo falla:

```bash
./actualizar.sh
```

Variables opcionales: `ANONIMIZADOR_REPO` y `ANONIMIZADOR_DIR` (por defecto
`~/.local/bin`). No reinicia servicios ni toca `config.toml`.

## Configuración

```bash
cp config.example.toml config.toml
```

Ajusta al menos:

```toml
[servidor]
puerto   = 8787
upstream = "https://api.anthropic.com"
proveedor = "anthropic"   # "anthropic" | "openai"
```

Cada proyecto puede tener su propio `config.toml` y su propio puerto. Arranca
una instancia por proyecto:

```bash
anonimizador --config proyectos/facturas.toml
anonimizador --config proyectos/mailing.toml
```

## Uso con el harness

En el harness, cambia únicamente la `baseURL`:

```text
http://127.0.0.1:8787
```

Las rutas expuestas son las del proveedor (`/v1/messages` y
`/v1/chat/completions`). La cabecera opcional `X-Anon-Session` elige la sesión
de anonimización y no se reenvía al proveedor.

## Verificación

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Ver el tráfico hacia el LLM

`scripts/llm-falso.py` hace de proveedor: imprime cada petición que recibe y
devuelve una respuesta que repite el primer seudónimo, para comprobar la vuelta.

```bash
# Terminal 1: proveedor falso que imprime el cuerpo
python3 scripts/llm-falso.py 9999

# Terminal 2: proxy apuntando al proveedor falso
cat > /tmp/prueba.toml <<'EOF'
[servidor]
puerto = 8899
upstream = "http://127.0.0.1:9999"
proveedor = "anthropic"
EOF
./target/release/anonimizador --config /tmp/prueba.toml

# Terminal 3: petición con datos personales
curl -s http://127.0.0.1:8899/v1/messages \
  -H 'content-type: application/json' \
  -d '{"model":"claude","max_tokens":64,"messages":[{"role":"user","content":"maria@example.com, NIF 12345678Z, IBAN ES91 2100 0418 4502 0005 1332"}]}'
```

En la terminal 1 se ve exactamente lo que saldría hacia el LLM (seudónimos); en
la 3, la respuesta con los datos reales restaurados. Los nombres sueltos en
texto libre solo se sustituyen si están en los diccionarios de `config.toml`.


## NER local (opcional)

Detecta nombres de persona (y direcciones, si se activan) en texto libre con un
modelo ONNX. No va en el binario por defecto: se compila con la feature `ner`,
que es Rust puro y mantiene el binario estático.

```bash
scripts/descargar-modelo-ner.sh        # ~/.local/share/stack-anonimizador/ner
cargo build --release --features ner
```

Configuración mínima:

```toml
[ner]
activo = true
modelo = "/home/tu-usuario/.local/share/stack-anonimizador/ner/modelo.onnx"
tokenizer = "/home/tu-usuario/.local/share/stack-anonimizador/ner/tokenizer.json"
configuracion = "/home/tu-usuario/.local/share/stack-anonimizador/ner/config.json"
etiquetas = ["PER"]
max_tokens = 128
```

- Solo **añade** tramos: nunca quita los de regex, checksums o diccionarios.
- Si el modelo no carga o la inferencia falla, la petición se rechaza.
- `etiquetas = ["PER"]` cubre nombres sin tocar topónimos públicos. Añade `LOC`
  o `ADDRESS_ES` para direcciones.
- Requiere el binario compilado con `--features ner`; si `ner.activo = true` y
  la feature no está, el proceso no arranca.

Prueba con modelo real (se omite si no hay modelo):

```bash
NER_MODEL_DIR=~/.local/share/stack-anonimizador/ner cargo test --features ner --test ner
```

## Compilar releases

`scripts/compilar-release.sh` compila el target actual (o los que se le pasen)
y deja los binarios en `dist/`:

```bash
scripts/compilar-release.sh
scripts/compilar-release.sh x86_64-unknown-linux-musl aarch64-unknown-linux-gnu
```

Los targets de Windows y macOS requieren su toolchain/SDK correspondiente.
No se usan GitHub Actions: los artefactos se generan y publican manualmente.

## Documentación

- `docs/ARQUITECTURA.md`
- `docs/DETECCION.md`
- `docs/PROXY.md`
- `docs/CONFIG.md`
- `docs/TAREAS.md`
