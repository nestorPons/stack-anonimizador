//! Transformación de un stream SSE compatible con OpenAI.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::sse::EventoSse;
use crate::restore::{BufferTexto, Restaurador};

pub struct FlujoOpenai {
    restaurador: Restaurador,
    textos: HashMap<u64, BufferTexto>,
    razonamientos: HashMap<u64, BufferTexto>,
    herramientas: HashMap<(u64, u64), String>,
    plantilla: Option<Value>,
}

impl FlujoOpenai {
    pub fn new(restaurador: Restaurador) -> Self {
        Self {
            restaurador,
            textos: HashMap::new(),
            razonamientos: HashMap::new(),
            herramientas: HashMap::new(),
            plantilla: None,
        }
    }

    pub fn procesar(&mut self, evento: EventoSse) -> Result<Vec<EventoSse>, String> {
        if evento.datos == "[DONE]" {
            let mut salida = Vec::new();
            self.flush_todos(&mut salida)?;
            salida.push(evento);
            return Ok(salida);
        }

        if evento.datos.is_empty() {
            return Ok(vec![evento]);
        }

        let Ok(mut value) = serde_json::from_str::<Value>(&evento.datos) else {
            return Ok(vec![evento]);
        };

        let Some(choices) = value.get("choices").and_then(Value::as_array) else {
            // Chunks de error o de uso: restaurar valores genéricamente.
            self.restaurador.json(&mut value);
            return Ok(vec![con_datos(&evento, value)?]);
        };

        if choices.is_empty() {
            self.restaurador.json(&mut value);
            return Ok(vec![con_datos(&evento, value)?]);
        }

        self.plantilla = Some(plantilla_de(&value));

        let mut salida = Vec::new();
        let mut emitir = false;

        if let Some(choices_mut) = value.get_mut("choices").and_then(Value::as_array_mut) {
            for choice in choices_mut.iter_mut() {
                let choice_index = choice.get("index").and_then(Value::as_u64).unwrap_or(0);
                let finish = choice.get("finish_reason").cloned().unwrap_or(Value::Null);
                let tiene_fin = !finish.is_null();

                let mut util = false;
                if let Some(delta) = choice.get_mut("delta").and_then(Value::as_object_mut) {
                    if let Some(Value::String(texto)) = delta.get_mut("content") {
                        let buffer = self.buffer_texto(choice_index);
                        *texto = buffer.empujar(texto);
                        util = true;
                    }

                    if let Some(Value::String(texto)) = delta.get_mut("reasoning_content") {
                        let buffer = self.buffer_razonamiento(choice_index);
                        *texto = buffer.empujar(texto);
                        util = true;
                    }

                    if let Some(refusal) = delta.get_mut("refusal") {
                        if let Some(texto) = refusal.as_str() {
                            *refusal = Value::String(self.restaurador.texto(texto));
                            util = true;
                        }
                    }

                    util |= procesar_tool_calls(delta, choice_index, &mut self.herramientas)?;
                    util |= procesar_function_call(delta, choice_index, &mut self.herramientas)?;

                    if delta.contains_key("role") || delta.contains_key("function_call") {
                        util = true;
                    }
                }

                if tiene_fin {
                    self.flush_choice(choice_index, &mut salida)?;
                    emitir = true;
                } else if util {
                    emitir = true;
                }
            }
        }

        if emitir {
            salida.push(con_datos(&evento, value)?);
        }
        Ok(salida)
    }

    pub fn terminar(&mut self) -> Result<Vec<EventoSse>, String> {
        let mut salida = Vec::new();
        self.flush_todos(&mut salida)?;
        Ok(salida)
    }

    fn buffer_texto(&mut self, choice: u64) -> &mut BufferTexto {
        if !self.textos.contains_key(&choice) {
            let buffer = self.restaurador.buffer();
            self.textos.insert(choice, buffer);
        }
        self.textos
            .get_mut(&choice)
            .expect("el buffer se acaba de insertar")
    }

    fn buffer_razonamiento(&mut self, choice: u64) -> &mut BufferTexto {
        if !self.razonamientos.contains_key(&choice) {
            let buffer = self.restaurador.buffer();
            self.razonamientos.insert(choice, buffer);
        }
        self.razonamientos
            .get_mut(&choice)
            .expect("el buffer se acaba de insertar")
    }

    fn flush_todos(&mut self, salida: &mut Vec<EventoSse>) -> Result<(), String> {
        let mut indices: HashSet<u64> = HashSet::new();
        indices.extend(self.textos.keys().copied());
        indices.extend(self.razonamientos.keys().copied());
        indices.extend(self.herramientas.keys().map(|(c, _)| *c));
        let mut indices: Vec<u64> = indices.into_iter().collect();
        indices.sort_unstable();
        for index in indices {
            self.flush_choice(index, salida)?;
        }
        Ok(())
    }

    fn flush_choice(&mut self, choice: u64, salida: &mut Vec<EventoSse>) -> Result<(), String> {
        if let Some(mut buffer) = self.textos.remove(&choice) {
            let pendiente = buffer.flush();
            if !pendiente.is_empty() {
                salida.push(self.chunk(choice, json!({"content": pendiente}), Value::Null)?);
            }
        }

        if let Some(mut buffer) = self.razonamientos.remove(&choice) {
            let pendiente = buffer.flush();
            if !pendiente.is_empty() {
                salida.push(self.chunk(
                    choice,
                    json!({"reasoning_content": pendiente}),
                    Value::Null,
                )?);
            }
        }

        let claves: Vec<u64> = self
            .herramientas
            .keys()
            .filter(|(c, _)| *c == choice)
            .map(|(_, t)| *t)
            .collect();
        for tool_index in claves {
            let parcial = self
                .herramientas
                .remove(&(choice, tool_index))
                .unwrap_or_default();
            if parcial.trim().is_empty() {
                continue;
            }
            let mut argumentos: Value = serde_json::from_str(&parcial).map_err(|_| {
                "los argumentos de herramienta en streaming no forman JSON válido".to_string()
            })?;
            self.restaurador.json(&mut argumentos);
            let restaurado = serde_json::to_string(&argumentos).map_err(|e| e.to_string())?;
            let delta = json!({
                "tool_calls": [{
                    "index": tool_index,
                    "function": {"arguments": restaurado}
                }]
            });
            salida.push(self.chunk(choice, delta, Value::Null)?);
        }

        Ok(())
    }

    fn chunk(&self, choice: u64, delta: Value, finish: Value) -> Result<EventoSse, String> {
        let mut base = self
            .plantilla
            .clone()
            .unwrap_or_else(|| json!({"object": "chat.completion.chunk"}));
        base["choices"] = json!([{
            "index": choice,
            "delta": delta,
            "finish_reason": finish
        }]);
        Ok(EventoSse {
            evento: None,
            datos: serde_json::to_string(&base).map_err(|e| e.to_string())?,
        })
    }
}

fn procesar_tool_calls(
    delta: &mut serde_json::Map<String, Value>,
    choice: u64,
    acumulados: &mut HashMap<(u64, u64), String>,
) -> Result<bool, String> {
    let Some(tool_calls) = delta.get_mut("tool_calls").and_then(Value::as_array_mut) else {
        return Ok(false);
    };

    let mut visibles = Vec::new();
    for tool_call in tool_calls.iter_mut() {
        let Some(call) = tool_call.as_object_mut() else {
            continue;
        };
        let tool_index = call.get("index").and_then(Value::as_u64).unwrap_or(0);
        let mut visible = false;

        if let Some(function) = call.get_mut("function").and_then(Value::as_object_mut) {
            if let Some(Value::String(fragmento)) = function.get_mut("arguments") {
                if !fragmento.is_empty() {
                    acumulados
                        .entry((choice, tool_index))
                        .or_default()
                        .push_str(fragmento);
                    *fragmento = String::new();
                }
            }
            visible |= function
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| !n.is_empty());
        }

        visible |= call
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty());
        visible |= call.get("type").is_some();

        if visible {
            visibles.push(tool_call.clone());
        }
    }

    let util = !visibles.is_empty();
    if util {
        delta.insert("tool_calls".into(), Value::Array(visibles));
    } else {
        delta.remove("tool_calls");
    }
    Ok(util)
}

fn procesar_function_call(
    delta: &mut serde_json::Map<String, Value>,
    choice: u64,
    acumulados: &mut HashMap<(u64, u64), String>,
) -> Result<bool, String> {
    let Some(function_call) = delta
        .get_mut("function_call")
        .and_then(Value::as_object_mut)
    else {
        return Ok(false);
    };

    if let Some(Value::String(fragmento)) = function_call.get_mut("arguments") {
        if !fragmento.is_empty() {
            acumulados
                .entry((choice, 0))
                .or_default()
                .push_str(fragmento);
            *fragmento = String::new();
        }
    }

    let visible = function_call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|n| !n.is_empty());
    if !visible {
        delta.remove("function_call");
    }
    Ok(visible)
}

fn plantilla_de(value: &Value) -> Value {
    let mut base = value.as_object().cloned().unwrap_or_default();
    base.remove("choices");
    base.remove("usage");
    Value::Object(base)
}

fn con_datos(evento: &EventoSse, value: Value) -> Result<EventoSse, String> {
    Ok(EventoSse {
        evento: evento.evento.clone(),
        datos: serde_json::to_string(&value).map_err(|e| e.to_string())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restaurador() -> Restaurador {
        Restaurador::de_pares(vec![
            ("<<EMAIL_1>>".into(), "maria@example.com".into()),
            ("Marta Ruiz".into(), "María López".into()),
        ])
    }

    fn evento(datos: Value) -> EventoSse {
        EventoSse {
            evento: None,
            datos: datos.to_string(),
        }
    }

    fn texto_de(eventos: &[EventoSse]) -> String {
        eventos
            .iter()
            .filter_map(|e| serde_json::from_str::<Value>(&e.datos).ok())
            .filter_map(|v| {
                v.get("choices")
                    .and_then(Value::as_array)
                    .and_then(|c| c.first())
                    .and_then(|c| c.get("delta"))
                    .and_then(|d| d.get("content"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect()
    }

    #[test]
    fn restaura_contenido_fragmentado() {
        let mut flujo = FlujoOpenai::new(restaurador());
        let mut todos = Vec::new();
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"role": "assistant"}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"content": "Hola Marta Ru"}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"content": "iz y <<EMA"}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"content": "IL_1>>"}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]
                })))
                .unwrap(),
        );
        let texto = texto_de(&todos);
        assert_eq!(texto, "Hola María López y maria@example.com");
    }

    #[test]
    fn acumula_argumentos_de_herramienta() {
        let mut flujo = FlujoOpenai::new(restaurador());
        let mut todos = Vec::new();
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"tool_calls": [
                        {"index": 0, "id": "t1", "type": "function", "function": {"name": "guardar", "arguments": ""}}
                    ]}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"tool_calls": [
                        {"index": 0, "function": {"arguments": "{\"email\":\"<<EMA"}}
                    ]}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"tool_calls": [
                        {"index": 0, "function": {"arguments": "IL_1>>\"}"}}
                    ]}, "finish_reason": null}]
                })))
                .unwrap(),
        );
        todos.extend(
            flujo
                .procesar(evento(json!({
                    "id": "c", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]
                })))
                .unwrap(),
        );

        let argumentos: Vec<String> = todos
            .iter()
            .filter_map(|e| serde_json::from_str::<Value>(&e.datos).ok())
            .filter_map(|v| {
                v["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"]
                    .as_str()
                    .map(str::to_string)
            })
            .collect();
        assert!(argumentos
            .iter()
            .any(|a| a == "{\"email\":\"maria@example.com\"}"));

        // Los fragmentos originales nunca llegan al cliente.
        let todo = todos
            .iter()
            .map(|e| e.datos.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!todo.contains("<<EMA"));
    }
}
