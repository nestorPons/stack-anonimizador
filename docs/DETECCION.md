# Detección y seudonimización

## Criterio: qué se anonimiza

Se anonimiza la **identidad de personas físicas** y lo que da **acceso**. Las
empresas, los importes, las fechas y el contenido público pasan tal cual.

| Se anonimiza | Pasa tal cual |
|---|---|
| Personas físicas: nombre, email, teléfono, dirección | Empresas y marcas (son públicas) |
| NIF/DNI/NIE, IBAN, tarjetas | Importes, fechas, cantidades |
| Clientes finales de los clientes | URLs y webs públicas |
| Secretos: claves API, tokens, contraseñas | Textos y contenido público |

Cada tipo tiene una acción en `config.toml`: `seudonimo`, `pasar` o `bloquear`
(ver `CONFIG.md`).

### Matices obligatorios

1. **Autónomos.** "Reformas Juan Pérez" es una persona física aunque sea una
   "empresa". Las sociedades se reconocen por forma jurídica (S.L., S.A., S.L.U.,
   S.C., S. Coop., etc.). Un nombre sin forma jurídica que parezca nombre de
   persona se trata como persona física. Ante la duda, anonimizar.
2. **Personas dentro de una empresa pública.** La empresa pasa, pero el email
   personal (`maria.lopez@empresa.com`) y el teléfono directo se enmascaran.
3. **Emails genéricos** (`info@`, `contacto@`, `facturacion@`): opción
   `email_generico = "pasar" | "seudonimo"`, por defecto `pasar`.
4. **Secretos:** acción por defecto `bloquear` (la petición no sale hacia el LLM).

## Capas de detección (de más barata a más cara)

1. **Secretos.** Regex de formatos conocidos (claves de proveedores, JWT,
   cabeceras `Authorization`, claves privadas PEM, cadenas de conexión) más una
   heurística de entropía para cadenas largas asignadas a nombres como `key`,
   `token`, `secret`, `password`.
2. **Estructurados con validación.** Regex + comprobación de dígito/letra de control.
3. **Diccionarios** (Aho-Corasick), opcionales: nombres de clientes finales
   conocidos, nombres propios frecuentes, apellidos. Se cargan desde ficheros
   locales indicados en config.
4. **NER local opcional** (fase 5, feature `ner`): nombres de persona y
   direcciones en texto libre. Falla cerrado: si está activo y no puede
   inferir, la petición se rechaza. Solo añade tramos; nunca quita los de las
   capas anteriores.
   - Modelo ONNX de clasificación de tokens (BERT español).
   - Ventanas de `max_tokens` con los tokens especiales del modelo.
   - Umbral de confianza por softmax (`ner.umbral`).
   - `B-`/`I-` se agrupan en un tramo; un `I-` sin `B-` inicia tramo.
   - Se recorta puntuación en los bordes y se unen tramos contiguos del mismo
     tipo separados solo por espacios.

## Reconocedores (fase 1 y 2)

| Reconocedor | Validación |
|---|---|
| `email` | Regex RFC razonable; separar genérico de personal |
| `telefono` | Móvil/fijo ES (`+34`, `0034`, 9 dígitos que empiezan por 6,7,8,9), con espacios, puntos o guiones |
| `nif` | DNI: 8 dígitos + letra (mod 23). NIF de sociedades (CIF): letra inicial + 7 dígitos + control |
| `nie` | X/Y/Z + 7 dígitos + letra (mod 23 tras sustituir) |
| `iban` | Cualquier país, validación mod 97; ES con 24 caracteres. Con o sin espacios |
| `tarjeta` | 13-19 dígitos, algoritmo de Luhn |
| `ss` | Nº de la Seguridad Social (12 dígitos), validación del control |
| `matricula` | Formato actual (4 dígitos + 3 consonantes) y anteriores |
| `direccion` | Heurística por prefijo (`C/`, `Calle`, `Avda.`, `Plaza`, `Paseo`...) + número + CP |
| `cp` | 5 dígitos válidos (01-52) solo si hay contexto de dirección |
| `secreto` | Ver capa 1 |

Las URLs públicas pasan. Se enmascaran solo los **parámetros y tokens** que
parezcan secretos o identificadores personales (`?token=...`, `?email=...`).

## Resolución de solapes

Si dos reconocedores marcan el mismo tramo:

1. Gana el más largo.
2. A igual longitud, gana el de mayor prioridad: `secreto` > `iban` >
   `tarjeta` > `nif/nie` > `email` > `telefono` > `direccion` > resto.

## Seudónimos

### Fase 1: etiquetas tipadas
Formato `<<TIPO_N>>` (por ejemplo `<<EMAIL_1>>`, `<<IBAN_2>>`). Simple y fácil de
restaurar, pero el modelo no puede razonar sobre el contenido.

### Fase 3: seudónimos realistas
Valores falsos con el mismo formato y estructura:

- Nombre: nombre y apellidos falsos del mismo género (lista local).
- Email: `nombre.falso@dominio-de-ejemplo.invalid`, conservando si es personal o genérico.
- IBAN y NIF: valores sintéticos **válidos por checksum** y que no
  correspondan a datos reales.
- Teléfono: número ficticio en rango no asignado.

Los seudónimos realistas no deben colisionar entre sí ni con valores reales
presentes en la misma sesión.

### Reglas comunes

- **Coherencia:** mismo valor normalizado → mismo seudónimo en toda la sesión.
- **Normalización de la clave:** IBAN sin espacios y en mayúsculas, email en
  minúsculas, teléfono solo dígitos con prefijo, NIF en mayúsculas.
- **Conservar el formato original** al restaurar: si el valor real aparecía
  como `ES12 3456 ...` con espacios, se restaura así.
- **Unicidad inversa:** dos seudónimos nunca pueden mapear al mismo valor ni al revés.

## Tests obligatorios por reconocedor

Cada reconocedor incluye en `tests/`:

- Casos válidos (con distintos formatos de escritura).
- Casos inválidos que deben **no** detectarse (checksum incorrecto).
- Bordes: valor al inicio/fin de cadena, pegado a puntuación, dentro de JSON,
  dentro de una URL, en medio de otra palabra.
- Falsos positivos típicos (números de pedido, referencias, fechas que parecen teléfonos).

Todos los datos de test son sintéticos.
