# Proxy, streaming y llamadas a herramientas

## Servidor

- Escucha **solo** en `127.0.0.1:<puerto>` (puerto en `config.toml`).
- Expone las mismas rutas que el proveedor (`/v1/messages`,
  `/v1/chat/completions`) y reenvía a la `upstream` configurada.
- Reenvía las cabeceras del cliente (incluida la autenticación) sin
  modificarlas ni registrarlas.
- Cabecera opcional `X-Anon-Session` para elegir sesión. Esta cabecera **no** se reenvía al upstream.

## Petición (cliente → LLM)

1. Leer el body completo y parsearlo como JSON según el proveedor.
2. Recorrer los campos con texto relevante (ver `ARQUITECTURA.md`).
3. Aplicar detección y sustituir según la política.
4. Si la política dice `bloquear` y se detecta algo → responder error `4xx` con un
   mensaje claro que indique **el tipo** detectado, nunca el valor. No reenviar.
5. Si el JSON no se puede parsear o hay un campo de tipo desconocido que podría
   contener texto: **fallo cerrado** (error, no reenviar).
6. Reenviar al upstream.

## Respuesta sin streaming (LLM → cliente)

1. Parsear el JSON de la respuesta.
2. Restaurar en bloques de texto y en argumentos de `tool_use`.
3. Devolver al cliente con el mismo código y cabeceras relevantes.

## Respuesta con streaming (SSE)

El LLM puede partir un seudónimo entre varios chunks (`<<EMA` + `IL_1>>`, o
`Marta Ru` + `iz`). El restaurador mantiene un **buffer de cola**:

- Mantener el final del texto emitido si es **prefijo de algún seudónimo
  conocido** de la sesión.
- Emitir lo que ya no puede ser parte de un seudónimo.
- Al terminar el bloque de contenido o la respuesta, vaciar el buffer.

### Llamadas a herramientas en streaming

Los argumentos JSON llegan como deltas fragmentados (en Anthropic,
`input_json_delta`). Decisión de diseño:

- **No** se emiten los deltas de un bloque `tool_use` a medida que llegan.
- Se acumulan en memoria hasta el fin del bloque (`content_block_stop`).
- Se restauran sobre el JSON completo y se emite un único delta con el JSON
  restaurado, seguido del evento de cierre.

Motivo: restaurar sobre fragmentos puede romper el JSON (por ejemplo, si el
valor real contiene comillas o saltos de línea que hay que escapar). Se
restaura sobre el **valor de la cadena JSON ya parseado** y se vuelve a
serializar para escapar correctamente.

### Propiedad de seguridad que debe cumplirse

Dado un texto cualquiera, el resultado de restaurar debe ser **idéntico** sin
importar dónde se partan los chunks. Test de propiedad obligatorio: partir el
stream en todas las posiciones posibles y comprobar que la salida es igual.

## Errores del upstream

Se devuelven al cliente tal cual (código y cuerpo), restaurando datos solo si
el cuerpo contiene seudónimos de la sesión.

## Qué no se registra nunca

Ni cuerpos, ni cabeceras, ni valores, ni fragmentos de valores. Por stderr, como
máximo: arranque, puerto, errores operativos y contadores por tipo
(`email: 3, iban: 1`).

## Límites

- Tamaño máximo de body configurable (por defecto 32 MiB). Por encima: error.
- Timeout configurable al upstream.
- Sin reintentos automáticos que dupliquen una petición con datos anonimizados.
