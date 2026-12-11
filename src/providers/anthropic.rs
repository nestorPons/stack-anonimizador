//! Anthropic Messages API (`/v1/messages`).

use serde_json::Value;

use super::{cerrado, ErrorProveedor};
use crate::config::{Config, PoliticaImagen};
use crate::detect::Detectores;
use crate::pseudonym::anonimizar;
use crate::restore::restaurar_json;
use crate::session::Sesion;

/// Anonimiza los campos de texto de una petición de Anthropic.
pub fn anonimizar_peticion(
    body: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let obj = body
        .as_object_mut()
        .ok_or_else(|| cerrado("el cuerpo no es un objeto JSON"))?;

    if let Some(system) = obj.get_mut("system") {
        anonimizar_sistema(system, cfg, detectores, sesion)?;
    }

    let messages = obj
        .get_mut("messages")
        .ok_or_else(|| cerrado("falta el campo messages"))?
        .as_array_mut()
        .ok_or_else(|| cerrado("messages debe ser un array"))?;

    for message in messages {
        let msg = message
            .as_object_mut()
            .ok_or_else(|| cerrado("cada mensaje debe ser un objeto"))?;
        let content = msg
            .get_mut("content")
            .ok_or_else(|| cerrado("cada mensaje debe tener content"))?;
        anonimizar_contenido(content, cfg, detectores, sesion)?;
    }

    Ok(())
}

/// Restaura los seudónimos en una respuesta de Anthropic.
pub fn restaurar_respuesta(body: &mut Value, sesion: &Sesion) {
    restaurar_json(body, sesion);
}

fn anonimizar_sistema(
    system: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    match system {
        Value::String(s) => {
            *s = anonimizar(s, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
            Ok(())
        }
        Value::Array(blocks) => {
            for block in blocks {
                let obj = block
                    .as_object_mut()
                    .ok_or_else(|| cerrado("los bloques de system deben ser objetos"))?;
                match tipo_bloque(obj)?.as_str() {
                    "text" => anonimizar_campo(obj, "text", cfg, detectores, sesion)?,
                    otro => return Err(cerrado(format!("bloque de system desconocido: {otro}"))),
                }
            }
            Ok(())
        }
        _ => Err(cerrado("system debe ser texto o un array de bloques")),
    }
}

fn anonimizar_contenido(
    content: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    match content {
        Value::String(s) => {
            *s = anonimizar(s, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
            Ok(())
        }
        Value::Array(blocks) => {
            for block in blocks {
                anonimizar_bloque(block, cfg, detectores, sesion)?;
            }
            Ok(())
        }
        _ => Err(cerrado(
            "el contenido de un mensaje debe ser texto o un array de bloques",
        )),
    }
}

fn anonimizar_bloque(
    block: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let obj = block
        .as_object_mut()
        .ok_or_else(|| cerrado("cada bloque de contenido debe ser un objeto"))?;

    match tipo_bloque(obj)?.as_str() {
        "text" => anonimizar_campo(obj, "text", cfg, detectores, sesion),
        "thinking" => {
            if obj.contains_key("thinking") {
                anonimizar_campo(obj, "thinking", cfg, detectores, sesion)
            } else {
                Ok(())
            }
        }
        // Contenido cifrado opaco del modelo: no es texto legible.
        "redacted_thinking" => Ok(()),
        "tool_use" => {
            if let Some(input) = obj.get_mut("input") {
                anonimizar_valor_json(input, cfg, detectores, sesion)?;
            }
            Ok(())
        }
        "server_tool_use" => {
            if let Some(input) = obj.get_mut("input") {
                anonimizar_valor_json(input, cfg, detectores, sesion)?;
            }
            Ok(())
        }
        "tool_result" => match obj.get_mut("content") {
            None | Some(Value::Null) => Ok(()),
            Some(Value::String(s)) => {
                *s = anonimizar(s, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
                Ok(())
            }
            Some(Value::Array(items)) => {
                for item in items {
                    anonimizar_bloque_resultado(item, cfg, detectores, sesion)?;
                }
                Ok(())
            }
            Some(_) => Err(cerrado(
                "tool_result.content debe ser texto o un array de bloques",
            )),
        },
        "image" => permitir_binario(cfg),
        "document" => permitir_binario(cfg),
        otro => Err(cerrado(format!("bloque de contenido desconocido: {otro}"))),
    }
}

/// Bloques permitidos dentro de `tool_result.content`.
fn anonimizar_bloque_resultado(
    block: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let obj = block
        .as_object_mut()
        .ok_or_else(|| cerrado("cada bloque de tool_result debe ser un objeto"))?;
    match tipo_bloque(obj)?.as_str() {
        "text" => anonimizar_campo(obj, "text", cfg, detectores, sesion),
        "image" => permitir_binario(cfg),
        "document" => permitir_binario(cfg),
        otro => Err(cerrado(format!(
            "bloque desconocido dentro de tool_result: {otro}"
        ))),
    }
}

fn permitir_binario(cfg: &Config) -> Result<(), ErrorProveedor> {
    match cfg.politica.imagenes {
        PoliticaImagen::Pasar => Ok(()),
        PoliticaImagen::Bloquear => Err(ErrorProveedor::ImagenBloqueada),
    }
}

fn tipo_bloque(obj: &serde_json::Map<String, Value>) -> Result<String, ErrorProveedor> {
    obj.get("type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| cerrado("un bloque de contenido no tiene type"))
}

fn anonimizar_campo(
    obj: &mut serde_json::Map<String, Value>,
    campo: &str,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let value = obj
        .get_mut(campo)
        .ok_or_else(|| cerrado(format!("un bloque de tipo texto no tiene {campo}")))?;
    let texto = value
        .as_str()
        .ok_or_else(|| cerrado(format!("el campo {campo} debe ser una cadena")))?;
    let anonimizado = anonimizar(texto, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
    *value = Value::String(anonimizado);
    Ok(())
}

fn anonimizar_valor_json(
    value: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    match value {
        Value::String(s) => {
            *s = anonimizar(s, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
        }
        Value::Array(items) => {
            for item in items {
                anonimizar_valor_json(item, cfg, detectores, sesion)?;
            }
        }
        Value::Object(map) => {
            // Las claves pertenecen al esquema de la herramienta: no se tocan.
            for v in map.values_mut() {
                anonimizar_valor_json(v, cfg, detectores, sesion)?;
            }
        }
        _ => {}
    }
    Ok(())
}

impl From<crate::pseudonym::AnonError> for ErrorProveedor {
    fn from(value: crate::pseudonym::AnonError) -> Self {
        match value {
            crate::pseudonym::AnonError::Bloqueado(kind) => ErrorProveedor::Bloqueado(kind),
            crate::pseudonym::AnonError::Deteccion(msg) => ErrorProveedor::Cerrado(msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::time::Duration;

    fn sesion() -> Sesion {
        Sesion::new(Duration::from_secs(60))
    }

    fn detectores() -> Detectores {
        Detectores::vacio()
    }

    #[test]
    fn anonimiza_system_mensajes_y_tool_use() {
        let cfg = Config::default();
        let mut s = sesion();
        let mut body = serde_json::json!({
            "model": "claude",
            "stream": false,
            "system": "Atiende a maria@example.com",
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "Mi IBAN es ES91 2100 0418 4502 0005 1332"},
                    {"type": "tool_use", "id": "t1", "name": "x", "input": {"email": "maria@example.com"}},
                    {"type": "tool_result", "tool_use_id": "t1", "content": [
                        {"type": "text", "text": "tel +34 600 123 456"}
                    ]}
                ]}
            ]
        });
        anonimizar_peticion(&mut body, &cfg, &detectores(), &mut s).unwrap();
        let serializado = body.to_string();
        assert!(!serializado.contains("maria@example.com"));
        assert!(!serializado.contains("ES91 2100"));
        assert!(!serializado.contains("600 123 456"));
        assert!(serializado.contains("<<EMAIL_1>>"));
        assert!(serializado.contains("<<IBAN_1>>"));
        assert!(serializado.contains("<<TELEFONO_1>>"));
    }

    #[test]
    fn acepta_streaming_y_anonimiza_igual() {
        let cfg = Config::default();
        let mut s = sesion();
        let mut body = serde_json::json!({
            "stream": true,
            "messages": [{"role": "user", "content": "maria@example.com"}]
        });
        anonimizar_peticion(&mut body, &cfg, &detectores(), &mut s).unwrap();
        assert!(!body.to_string().contains("maria@example.com"));
    }

    #[test]
    fn rechaza_imagen_por_defecto() {
        let cfg = Config::default();
        let mut s = sesion();
        let mut body = serde_json::json!({
            "messages": [{"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "data": "AAAA"}}
            ]}]
        });
        assert_eq!(
            anonimizar_peticion(&mut body, &cfg, &detectores(), &mut s),
            Err(ErrorProveedor::ImagenBloqueada)
        );
    }

    #[test]
    fn rechaza_bloque_desconocido() {
        let cfg = Config::default();
        let mut s = sesion();
        let mut body = serde_json::json!({
            "messages": [{"role": "user", "content": [
                {"type": "raro", "text": "hola"}
            ]}]
        });
        assert!(matches!(
            anonimizar_peticion(&mut body, &cfg, &detectores(), &mut s),
            Err(ErrorProveedor::Cerrado(_))
        ));
    }

    #[test]
    fn secreto_bloquea_la_peticion() {
        let cfg = Config::default();
        let mut s = sesion();
        let mut body = serde_json::json!({
            "messages": [{"role": "user", "content": "password = \"hunter2hunter2\""}]
        });
        assert!(matches!(
            anonimizar_peticion(&mut body, &cfg, &detectores(), &mut s),
            Err(ErrorProveedor::Bloqueado(crate::detect::Kind::Secreto))
        ));
    }
}
