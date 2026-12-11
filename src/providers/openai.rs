//! API compatible con OpenAI (`/v1/chat/completions`).

use serde_json::Value;

use super::{cerrado, ErrorProveedor};
use crate::config::{Config, PoliticaImagen};
use crate::detect::Detectores;
use crate::pseudonym::anonimizar;
use crate::session::Sesion;

/// Anonimiza los campos de texto de una petición compatible con OpenAI.
pub fn anonimizar_peticion(
    body: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let obj = body
        .as_object_mut()
        .ok_or_else(|| cerrado("el cuerpo no es un objeto JSON"))?;

    let messages = obj
        .get_mut("messages")
        .ok_or_else(|| cerrado("falta el campo messages"))?
        .as_array_mut()
        .ok_or_else(|| cerrado("messages debe ser un array"))?;

    for message in messages {
        let msg = message
            .as_object_mut()
            .ok_or_else(|| cerrado("cada mensaje debe ser un objeto"))?;

        if let Some(content) = msg.get_mut("content") {
            anonimizar_contenido(content, cfg, detectores, sesion)?;
        }

        if let Some(tool_calls) = msg.get_mut("tool_calls") {
            let calls = tool_calls
                .as_array_mut()
                .ok_or_else(|| cerrado("tool_calls debe ser un array"))?;
            for call in calls {
                let call = call
                    .as_object_mut()
                    .ok_or_else(|| cerrado("cada tool_call debe ser un objeto"))?;
                anonimizar_funcion(call, cfg, detectores, sesion)?;
            }
        }

        if let Some(function_call) = msg.get_mut("function_call") {
            let fc = function_call
                .as_object_mut()
                .ok_or_else(|| cerrado("function_call debe ser un objeto"))?;
            anonimizar_argumentos(fc, cfg, detectores, sesion)?;
        }
    }

    Ok(())
}

fn anonimizar_contenido(
    content: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    match content {
        Value::Null => Ok(()),
        Value::String(s) => {
            *s = anonimizar(s, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                anonimizar_parte(item, cfg, detectores, sesion)?;
            }
            Ok(())
        }
        _ => Err(cerrado(
            "el contenido de un mensaje debe ser texto, null o un array",
        )),
    }
}

fn anonimizar_parte(
    item: &mut Value,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let obj = item
        .as_object_mut()
        .ok_or_else(|| cerrado("cada parte de contenido debe ser un objeto"))?;
    let tipo = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| cerrado("una parte de contenido no tiene type"))?
        .to_string();

    match tipo.as_str() {
        "text" => {
            let texto = obj
                .get_mut("text")
                .ok_or_else(|| cerrado("una parte de texto no tiene text"))?
                .as_str()
                .ok_or_else(|| cerrado("el campo text debe ser una cadena"))?;
            let anonimizado =
                anonimizar(texto, cfg, detectores, sesion).map_err(ErrorProveedor::from)?;
            obj.insert("text".into(), Value::String(anonimizado));
            Ok(())
        }
        "image_url" | "input_image" => {
            let url = obj
                .get("image_url")
                .and_then(|v| v.as_str().or_else(|| v.get("url").and_then(Value::as_str)))
                .unwrap_or("");
            if url.starts_with("data:") || url.is_empty() {
                permitir_binario(cfg)
            } else {
                // URL pública: pasa tal cual.
                Ok(())
            }
        }
        otro => Err(cerrado(format!("parte de contenido desconocida: {otro}"))),
    }
}

fn anonimizar_funcion(
    call: &mut serde_json::Map<String, Value>,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    if let Some(function) = call.get_mut("function") {
        let funcion = function
            .as_object_mut()
            .ok_or_else(|| cerrado("function debe ser un objeto"))?;
        anonimizar_argumentos(funcion, cfg, detectores, sesion)?;
    }
    Ok(())
}

fn anonimizar_argumentos(
    funcion: &mut serde_json::Map<String, Value>,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<(), ErrorProveedor> {
    let Some(arguments) = funcion.get_mut("arguments") else {
        return Ok(());
    };

    match arguments {
        Value::String(texto) => {
            if texto.trim().is_empty() {
                return Ok(());
            }
            let mut value: Value = serde_json::from_str(texto)
                .map_err(|_| cerrado("los arguments de una herramienta no son JSON válido"))?;
            anonimizar_valor_json(&mut value, cfg, detectores, sesion)?;
            *texto = serde_json::to_string(&value)
                .map_err(|_| cerrado("no se pudieron serializar los arguments"))?;
            Ok(())
        }
        Value::Object(_) | Value::Array(_) => {
            anonimizar_valor_json(arguments, cfg, detectores, sesion)?;
            Ok(())
        }
        Value::Null => Ok(()),
        _ => Err(cerrado("arguments debe ser una cadena JSON")),
    }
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
            for v in map.values_mut() {
                anonimizar_valor_json(v, cfg, detectores, sesion)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn permitir_binario(cfg: &Config) -> Result<(), ErrorProveedor> {
    match cfg.politica.imagenes {
        PoliticaImagen::Pasar => Ok(()),
        PoliticaImagen::Bloquear => Err(ErrorProveedor::ImagenBloqueada),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn detectores() -> Detectores {
        Detectores::vacio()
    }

    #[test]
    fn anonimiza_mensajes_y_argumentos() {
        let cfg = Config::default();
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let mut body = serde_json::json!({
            "model": "gpt",
            "messages": [
                {"role": "system", "content": "Atiende a maria@example.com"},
                {"role": "user", "content": [
                    {"type": "text", "text": "IBAN ES91 2100 0418 4502 0005 1332"},
                    {"type": "image_url", "image_url": {"url": "https://ejemplo.com/foto.png"}}
                ]},
                {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "c1", "type": "function", "function": {
                        "name": "guardar", "arguments": "{\"email\":\"maria@example.com\"}"
                    }}
                ]},
                {"role": "tool", "tool_call_id": "c1", "content": "tel +34 600 123 456"}
            ]
        });
        anonimizar_peticion(&mut body, &cfg, &detectores(), &mut sesion).unwrap();
        let serializado = body.to_string();
        assert!(!serializado.contains("maria@example.com"));
        assert!(!serializado.contains("ES91 2100"));
        assert!(!serializado.contains("600 123 456"));
        assert!(serializado.contains("<<EMAIL_1>>"));
    }

    #[test]
    fn imagen_data_uri_se_bloquea() {
        let cfg = Config::default();
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let mut body = serde_json::json!({
            "messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}}
            ]}]
        });
        assert_eq!(
            anonimizar_peticion(&mut body, &cfg, &detectores(), &mut sesion),
            Err(ErrorProveedor::ImagenBloqueada)
        );
    }

    #[test]
    fn arguments_invalidos_son_fallo_cerrado() {
        let cfg = Config::default();
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let mut body = serde_json::json!({
            "messages": [{"role": "assistant", "content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "x", "arguments": "{roto"}}
            ]}]
        });
        assert!(matches!(
            anonimizar_peticion(&mut body, &cfg, &detectores(), &mut sesion),
            Err(ErrorProveedor::Cerrado(_))
        ));
    }
}
