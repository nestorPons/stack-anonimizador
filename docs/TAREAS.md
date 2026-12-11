# Tareas

Trabaja en orden. Marca cada casilla al terminar. No pases a la fase siguiente
sin cumplir los **criterios de aceptación** de la actual.

Antes de cerrar cualquier tarea: `cargo fmt --check`, `cargo clippy -- -D warnings`
y `cargo test` deben pasar.

---

## Fase 0 — Esqueleto

- [x] `cargo init` con edición 2021 y las dependencias de `AGENTS.md`.
- [x] Estructura de carpetas de `AGENTS.md`.
- [x] `config.rs`: carga y validación de `config.toml` según `CONFIG.md`
      (claves desconocidas, acciones inválidas, `secreto = "pasar"` prohibido).
- [x] `config.example.toml` con el ejemplo de `CONFIG.md`.
- [x] Fichero `VERSION` con `0.1.0`.

**Aceptación:** `cargo run -- --config config.example.toml` arranca, valida y escucha en `127.0.0.1`.

---

## Fase 1 — MVP: proxy transparente con detección básica

- [x] Servidor `axum` en `127.0.0.1` que reenvía a `upstream` sin modificar (modo paso).
- [x] `providers/anthropic.rs`: parseo de petición (`system`, `messages`, bloques `text`,
      `tool_use`, `tool_result`).
- [x] `session.rs`: tabla valor↔seudónimo en memoria con TTL y `zeroize`.
- [x] Reconocedores con validación: `email`, `telefono`, `nif`, `nie`, `iban`, `tarjeta`.
- [x] Reconocedor de `secreto` (regex + entropía) con acción `bloquear`.
- [x] Resolución de solapes según `DETECCION.md`.
- [x] Seudónimos en modo `etiqueta` (`<<TIPO_N>>`) coherentes en la sesión.
- [x] Anonimización de la petición y restauración de la respuesta **sin streaming**.
- [x] Fallo cerrado ante JSON inválido o campos desconocidos.
- [x] Rechazo de imágenes según `politica.imagenes`.
- [x] Tests: un LLM falso (servidor local de test) comprueba que el upstream recibe
      seudónimos y el cliente recibe datos reales.

**Aceptación:**
- Un prompt con email + IBAN de prueba llega al upstream falso sin los valores reales.
- La respuesta del cliente contiene los valores reales.
- Un secreto en el prompt devuelve error y **no** llega nada al upstream.
- Ninguna salida por stderr contiene valores reales (test automatizado).

---

## Fase 2 — Streaming y llamadas a herramientas

- [x] Streaming SSE de Anthropic con restaurador y buffer de cola (`PROXY.md`).
- [x] Acumulación de `tool_use` hasta `content_block_stop`, restauración sobre el
      JSON parseado y emisión de un único delta.
- [x] Test de propiedad: partir el stream en todas las posiciones posibles da la
      misma salida.
- [x] Test de `tool_use` con valores que contienen comillas, saltos de línea y unicode.
- [x] `providers/openai.rs` con streaming y `tool_calls`.
- [x] Reconocedores restantes: `ss`, `matricula`, `direccion`, `cp`, parámetros
      sensibles en URLs.
- [x] Distinción sociedad / autónomo (`DETECCION.md`, matices).
- [x] Email genérico vs personal.

**Aceptación:**
- Una sesión real con opencode (lectura de fichero con datos de prueba + edición)
  funciona de principio a fin y el fichero resultante contiene datos reales, no seudónimos.
- El test de partición de chunks pasa para todos los casos.

---

## Fase 3 — Seudónimos realistas y diccionarios

- [x] `pseudonym.rs`: modo `realista` (nombres, emails, IBAN y NIF sintéticos válidos por checksum).
- [x] Garantía de no colisión con valores reales de la sesión.
- [x] Conservar el formato original al restaurar (espacios, mayúsculas).
- [x] Diccionarios Aho-Corasick desde ficheros (`clientes_finales`, `nombres`, `apellidos`).
- [x] El buffer de streaming trabaja también con seudónimos realistas
      (prefijo de cualquier seudónimo conocido).

**Aceptación:** con `modo = "realista"` un flujo de gráficas y de mailing de prueba
produce resultados correctos y los nombres reales aparecen en la salida final.

---

## Fase 4 — Empaquetado y mantenimiento

- [x] Compilación estática y release de Linux x86_64 (musl) publicada como v0.1.0.
- [ ] Releases para Linux aarch64, Windows y macOS.
- [x] `actualizar.sh`: consulta la última release, verifica el SHA-256, prueba
      que el binario arranca y responde en `/health`, guarda copia del anterior
      y revierte si el nuevo falla.
- [x] `--version` en el binario (lo usa el actualizador).
- [x] Barrido periódico de sesiones expiradas (`iniciar_barrido`, cada TTL/4
      acotado a 5 min): sin tráfico, los valores reales ya no permanecen en
      memoria hasta la siguiente petición.
- [x] Test de extremo a extremo del binario real (`tests/e2e.rs`): texto,
      streaming partido entre chunks y `tool_use`.
- [x] Licencia MIT (`LICENSE`).
- [x] README breve de instalación.
- [x] `VERSION` y tags gestionados por este repo (v0.1.0).

**Aceptación:** instalar en una máquina limpia sin Rust ni dependencias y
arrancar con un solo comando.

---

## Fase 5 — NER local (recuperada)

> Recuperada por decisión del proyecto. El NER es una capa **opcional** que solo
> **añade** tramos: nunca sustituye ni elimina lo que detectan regex, checksums
> o diccionarios.

- [x] Feature de Cargo `ner` con runtime ONNX en Rust puro (`tract-onnx`), sin
      romper el binario estático ni depender de ONNX Runtime externo.
- [x] Tokenizer desde `tokenizer.json` (crate `tokenizers`, sin features que
      compilen C).
- [x] Modelo **fuera del repo**: `scripts/descargar-modelo-ner.sh` lo baja a
      `~/.local/share/stack-anonimizador/ner/` y verifica su hash.
- [x] Token classification: ventanas de `max_tokens` con tokens especiales,
      agrupación BIO, umbral de confianza configurable y offsets a tramos.
- [x] Mapeo de etiquetas a `Kind`: `PER`/`PERSON_NAME` → `PersonaNombre`,
      `LOC`/`ADDRESS_ES` → `Direccion`, etc.
- [x] Solo se aplica a texto libre; desactivado por defecto.
- [x] Fallo cerrado: si `ner.activo = true` y el modelo no carga o falla la
      inferencia, la petición se rechaza (nunca se degrada en silencio).
- [x] Medir y documentar la latencia añadida en CPU: ~1,3 s por ventana de
      128 tokens con fp32 en CPU de 4 núcleos (release, tract); el modelo
      cuantizado tarda ~3,4 s. La caché por huella evita repetir textos.
- [ ] Optimización pendiente: ejecutar la inferencia en `spawn_blocking` y
      cachear por hash de texto, para no bloquear el runtime ni repetir
      ventanas ya analizadas.
- [x] Tests de agrupación BIO y solapes con datos sintéticos (sin modelo), y
      test con modelo real (`tests/ner.rs`).

**Modelo por defecto:** `SantiMB/bert-spanish-cased-ner-onnx` (BERT español,
Apache-2.0, 418 MB fp32). Etiquetas `PER/LOC/ORG/MISC`; por defecto solo se
anonimiza `PER`. El cuantizado (110 MB) funciona pero tract lo ejecuta ~2,5x
más lento.


**Aceptación:** mejora medible de la detección de nombres sueltos sin romper las
fases anteriores y sin afectar al build por defecto.

---

## Siempre

- Sin dependencias nuevas sin justificarlas.
- Sin ficheros `.md` adicionales de notas o logs.
- Ante una ambigüedad de diseño, preguntar.
