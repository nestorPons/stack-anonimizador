# AGENTS.md — stack-anonimizador

Lee este fichero entero antes de tocar nada. Después lee, en este orden:
`docs/ARQUITECTURA.md` → `docs/DETECCION.md` → `docs/PROXY.md` → `docs/CONFIG.md` → `docs/TAREAS.md`.

## Qué es este proyecto

Un proxy HTTP local, escrito en Rust, que se interpone entre un harness de
agente (opencode u otro) y la API de un LLM.

- **Hacia el LLM:** sustituye datos personales por seudónimos.
- **Desde el LLM:** restaura los datos reales **antes** de que el harness haga nada con la respuesta.

Es imperceptible para el usuario: al usuario, a los logs, a la documentación y
a las herramientas les llegan siempre los datos reales. **Solo el tramo
proxy ↔ LLM contiene datos seudonimizados.**

## Tarea única

Anonimizar lo que se envía al LLM y des-anonimizar lo que se recibe. Nada más.

### Lo que este proyecto NO hace (no lo añadas aunque parezca útil)

- No escribe logs de auditoría, ni documentación, ni ficheros `.md` de seguimiento.
  Eso lo gestiona `stack-docs` (https://github.com/nestorPons/stack-docs). Este
  proyecto no sabe que existe.
- No decide permisos, confirmaciones humanas, ni qué comandos se ejecutan. Eso es del harness.
- No persiste nada: las equivalencias viven solo en memoria y solo durante la sesión.
- No es multi-inquilino ni un servicio compartido. Cada instalación es independiente.
- No depende de otros stacks ni coordina versiones con ellos.
- No contiene lógica de negocio (facturas, mailing, redes sociales, etc.).

## Reglas de diseño no negociables

1. **Fallo cerrado.** Si no se puede anonimizar con certeza (error de parseo,
   body desconocido, fallo interno), se devuelve un error al cliente y **no se
   reenvía nada al LLM**.
2. **Solo `127.0.0.1`.** El proxy nunca escucha en otra interfaz.
3. **Los valores reales nunca se escriben a disco ni a logs.** Ni siquiera en
   modo debug. Lo máximo que se puede emitir por stderr son tipos y contadores
   (`email: 3`), jamás el valor ni un fragmento.
4. **Cabeceras de autenticación:** se reenvían sin tocar al proveedor. No se
   anonimizan, no se guardan, no se registran.
5. **Coherencia dentro de la sesión.** El mismo valor real produce siempre el
   mismo seudónimo dentro de una sesión.
6. **Anonimización por tipo.** Solo se enmascara lo que `config.toml` marca
   como `seudonimo` o `bloquear`. Lo marcado como `pasar` no se toca. Ver
   `docs/CONFIG.md` y `docs/DETECCION.md`.
7. **Ante la duda, anonimizar.** Los falsos positivos son aceptables, las fugas no.

## Stack técnico

- Rust estable, edición 2021, binario estático (objetivo: Linux x86_64/aarch64,
  Windows, macOS). Sin runtime ni dependencias externas en el equipo del usuario.
- `tokio` + `axum` + `hyper` (servidor), `reqwest` con `rustls` (cliente al LLM).
- `serde`, `serde_json`, `toml` (config).
- `regex` (patrones), `aho-corasick` (diccionarios).
- `zeroize` para limpiar valores sensibles de memoria al cerrar la sesión.
- Tabla de sesión en memoria con TTL (`moka` o `HashMap` + expiración propia).
- NER local (`tract-onnx`, Rust puro) es **opcional**, detrás de una feature de
  Cargo (`--features ner`), apagada por defecto. El modelo vive fuera del repo
  (`scripts/descargar-modelo-ner.sh`). Fase 5.
- Evita añadir dependencias nuevas sin necesidad. Cada una debe justificarse.

## Estructura prevista

```
stack-anonimizador/
  AGENTS.md
  Cargo.toml
  VERSION                # versión de ESTE stack (la gestiona este repo)
  config.example.toml
  actualizar.sh          # actualizador de ESTE stack (lo escribe el humano)
  src/
    main.rs
    config.rs
    proxy/               # servidor, rutas, streaming
    providers/           # anthropic.rs, openai.rs (parseo de cada API)
    detect/              # un módulo por reconocedor
    session.rs           # tabla de equivalencias en memoria
    pseudonym.rs         # generación de seudónimos
    restore.rs           # des-anonimización, incluido el buffer de streaming
  tests/
  docs/
```

## Convenciones de trabajo

- Idioma del código: identificadores en inglés; comentarios y docs en español.
- `cargo fmt` y `cargo clippy -- -D warnings` deben pasar antes de dar nada por terminado.
- `cargo test` debe pasar. Cada reconocedor lleva tests con casos válidos,
  inválidos y bordes (ver `docs/DETECCION.md`).
- No inventes datos reales en tests: usa valores sintéticos (NIF/IBAN de prueba válidos por checksum).
- Trabaja por tareas de `docs/TAREAS.md`, en orden. Marca la casilla al
  terminarla y no pases a la siguiente fase sin criterios de aceptación cumplidos.
- Commits pequeños y descriptivos. No hagas `git push` ni crees tags: eso lo hace el humano.
- Si algo del diseño es ambiguo o contradice estos documentos, **pregunta**
  en lugar de decidir en silencio.
- No generes ficheros `.md` adicionales (notas, logs, resúmenes). Si hay algo
  que documentar, indícaselo al humano para que lo registre en `stack-docs`.

## Comandos habituales

```bash
cargo build --release
cargo test
cargo clippy -- -D warnings
cargo fmt --check
cargo run -- --config config.toml
```

## Prueba de humo esperada (cuando exista el MVP)

1. Arrancar el proxy.
2. Apuntar el harness a `http://127.0.0.1:<puerto>` como `baseURL`.
3. Enviar un prompt con un email y un IBAN de prueba.
4. Comprobar (con un servidor LLM falso en tests) que el upstream recibe seudónimos.
5. Comprobar que el cliente recibe la respuesta con los datos reales.
