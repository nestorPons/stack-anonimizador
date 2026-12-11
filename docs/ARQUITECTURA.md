# Arquitectura

## Flujo

```
usuario / harness / logs / docs / herramientas   (datos reales)
        │
        ▼
 ┌─────────────────────────────────────────────┐
 │ anonimizador (127.0.0.1)                    │
 │                                             │
 │  petición:  real ──► seudónimo   ──────────────► LLM
 │  respuesta: real ◄── seudónimo   ◄────────────── LLM
 │                                             │
 │  tabla de sesión (solo memoria, con TTL)    │
 └─────────────────────────────────────────────┘
        │
        ▼
 el harness recibe datos reales y ejecuta, registra y documenta
```

El harness solo cambia su `baseURL`. No hay SDK, ni librería, ni cambios de
código en él.

## Principios

- **Una sola tarea.** Anonimizar de ida, des-anonimizar de vuelta.
- **Transparente.** La API que expone es la misma que la del proveedor, con el
  mismo formato de petición y respuesta.
- **Sin estado persistente.** Las equivalencias viven en memoria y se descartan
  al expirar la sesión o al cerrar el proceso.
- **Fallo cerrado.** Ante cualquier duda o error, no se reenvía nada al LLM.
- **Independiente.** No conoce otros stacks. No escribe logs ni documentación.

## Qué se anonimiza en una petición

Se recorre el JSON de la petición y se aplica la detección a todos los campos
que contengan texto que llegará al modelo:

- Prompt de sistema.
- Mensajes de usuario y de asistente (bloques de texto).
- Argumentos de `tool_use` previos (JSON de entrada de herramientas).
- Contenido de `tool_result` (por ejemplo, el contenido de ficheros que ha leído el harness).

No se tocan: cabeceras de autenticación, nombre del modelo, parámetros de
generación (`max_tokens`, `temperature`...), nombres de herramientas y
esquemas de herramientas.

### Imágenes y contenido binario

Una imagen puede contener datos personales y no se puede seudonimizar con
fiabilidad. Comportamiento configurable (`imagenes` en `config.toml`):

- `bloquear` (por defecto): la petición se rechaza con un error claro.
- `pasar`: se reenvía sin tocar. El usuario asume el riesgo.

## Qué se restaura en una respuesta

- Texto de la respuesta (bloques de texto, también en streaming).
- Argumentos de las llamadas a herramientas (`tool_use`). Es crítico: el
  harness debe recibir el valor real, no el seudónimo, para que la acción
  funcione.

## Sesión

- Una sesión es el ámbito en el que el mismo valor real ↔ mismo seudónimo.
- Identificador de sesión: cabecera `X-Anon-Session` si existe; si no, una
  sesión por defecto asociada al puerto/config con que arrancó el proceso.
- La tabla se guarda en memoria con TTL (por defecto 8 horas de inactividad).
- Un barrido periódico (TTL/4, máximo 5 minutos) purga las sesiones expiradas
  aunque no lleguen peticiones nuevas.
- Al expirar o cerrar, se limpian los valores con `zeroize`.

## Proveedores soportados

Orden de implementación:

1. Anthropic Messages API (`/v1/messages`), con streaming SSE.
2. API compatible con OpenAI (`/v1/chat/completions`), con streaming SSE.

Cada proveedor vive en `src/providers/` con su propio parseo. El núcleo de
detección y sesión no sabe nada de ellos: trabaja sobre cadenas de texto.

## Despliegue

Un binario por instalación. Cada instalación es independiente: su propio
`config.toml`, su propia sesión en memoria, su propia versión. El fichero
`VERSION` y el script `actualizar.sh` pertenecen a este repo.
