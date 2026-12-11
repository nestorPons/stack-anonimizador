# Configuración

Un único fichero `config.toml` por instalación. El repositorio incluye
`config.example.toml` como plantilla. Si falta una clave, se aplica el valor
por defecto indicado aquí.

## Ejemplo completo

```toml
[servidor]
puerto      = 8787
upstream    = "https://api.anthropic.com"   # o la URL de la API compatible con OpenAI
proveedor   = "anthropic"                    # "anthropic" | "openai"
max_body_mb = 32
timeout_s   = 300

[sesion]
ttl_horas = 8

[politica]
imagenes        = "bloquear"   # "bloquear" | "pasar"
email_generico  = "pasar"      # info@, contacto@, facturacion@...

# Acción por tipo: "seudonimo" | "pasar" | "bloquear"
[tipos]
persona_nombre = "seudonimo"
email          = "seudonimo"
telefono       = "seudonimo"
direccion      = "seudonimo"
nif            = "seudonimo"
nie            = "seudonimo"
iban           = "seudonimo"
tarjeta        = "seudonimo"
ss             = "seudonimo"
matricula      = "seudonimo"
cliente_final  = "seudonimo"
autonomo       = "seudonimo"
secreto        = "bloquear"

empresa        = "pasar"
importe        = "pasar"
fecha          = "pasar"
url_publica    = "pasar"

[seudonimos]
modo = "etiqueta"   # "etiqueta" (fase 1) | "realista" (fase 3)

[diccionarios]
# Ficheros locales, uno por línea. Opcionales.
clientes_finales = []   # ej. ["datos/clientes_finales.txt"]
nombres          = []
apellidos        = []

[ner]
activo = false     # requiere compilar con --features ner (fase 5)
modelo = ""
```

## Reglas

- **Fallo cerrado** no es configurable: siempre activo.
- `secreto = "pasar"` está **prohibido**: si aparece, el proceso no arranca.
- Una clave desconocida en `[tipos]` es un error de arranque (evita erratas
  que dejen un tipo sin proteger sin darse cuenta).
- Un valor de acción no válido es un error de arranque.
- El fichero se lee solo al arrancar. Para aplicar cambios, reiniciar el proceso.

## Un config por proyecto

Cada proyecto (facturas, mailing, desarrollo...) puede usar su propio
`config.toml` con **otro puerto**, arrancando una instancia por proyecto:

```bash
anonimizador --config proyectos/facturas.toml    # puerto 8787
anonimizador --config proyectos/mailing.toml     # puerto 8788
```

El harness de cada carpeta apunta a su puerto. Así no hace falta ninguna
lógica de proyectos dentro del anonimizador.

## Perfiles de ejemplo

| Proyecto | Ajustes relevantes |
|---|---|
| Facturas | Personas, NIF, IBAN, email y teléfono con `seudonimo`; `importe` y `fecha` con `pasar` para que el modelo pueda razonar y graficar |
| Mailing a empresas | `empresa` y `url_publica` con `pasar`; personas, emails y teléfonos con `seudonimo` |
| Desarrollo | `secreto = "bloquear"`; el resto con `pasar` salvo datos personales presentes en fixtures |
