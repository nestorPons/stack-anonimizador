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
