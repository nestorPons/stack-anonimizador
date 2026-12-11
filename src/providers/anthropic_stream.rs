//! Transformación de un stream SSE de Anthropic con restauración incremental.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::sse::EventoSse;
use crate::restore::{BufferTexto, Restaurador};

#[derive(Debug, Clone, Copy)]
enum TipoTexto {
    Texto,
    Pensamiento,
}

impl TipoTexto {
    fn delta_type(self) -> &'static str {
        match self {
            TipoTexto::Texto => "text_delta",
            TipoTexto::Pensamiento => "thinking_delta",
        }
    }

    fn campo(self) -> &'static str {
        match self {
            TipoTexto::Texto => "text",
            TipoTexto::Pensamiento => "thinking",
        }
    }
}

pub struct FlujoAnthropic {
    restaurador: Restaurador,
    textos: HashMap<u64, (BufferTexto, TipoTexto)>,
    herramientas: HashMap<u64, String>,
}

impl FlujoAnthropic {
    pub fn new(restaurador: Restaurador) -> Self {
        Self {
            restaurador,
            textos: HashMap::new(),
            herramientas: HashMap::new(),
        }
    }

    pub fn procesar(&mut self, evento: EventoSse) -> Result<Vec<EventoSse>, String> {
        if evento.datos.is_empty() {
            return Ok(vec![evento]);
        }
        let Ok(mut value) = serde_json::from_str::<Value>(&evento.datos) else {
            // Un evento no JSON no puede contener seudónimos estructurados.
            return Ok(vec![evento]);
        };

        let tipo = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut salida = Vec::new();
        match tipo.as_str() {
            "content_block_start" => {
                let index = indice(&value);
                let tipo_bloque = value
                    .get("content_block")
                    .and_then(|b| b.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();

                match tipo_bloque.as_str() {
                    "text" => {
                        let mut buffer = self.restaurador.buffer();
                        if let Some(texto) = value["content_block"]["text"].as_str() {
                            let restaurado = buffer.empujar(texto);
                            value["content_block"]["text"] = Value::String(restaurado);
                        }
                        self.textos.insert(index, (buffer, TipoTexto::Texto));
                    }
                    "thinking" => {
                        let mut buffer = self.restaurador.buffer();
                        if let Some(texto) = value["content_block"]["thinking"].as_str() {
                            let restaurado = buffer.empujar(texto);
                            value["content_block"]["thinking"] = Value::String(restaurado);
                        }
                        self.textos.insert(index, (buffer, TipoTexto::Pensamiento));
                    }
                    "tool_use" | "server_tool_use" => {
                        self.herramientas.entry(index).or_default();
                        self.restaurador.json(&mut value);
                    }
                    _ => {}
                }
                salida.push(con_datos(&evento, value)?);
            }
            "content_block_delta" => {
                let index = indice(&value);
                let tipo_delta = value
                    .get("delta")
                    .and_then(|d| d.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();

                match tipo_delta.as_str() {
                    "text_delta" => {
                        self.procesar_texto(&mut value, index, TipoTexto::Texto)?;
                    }
                    "thinking_delta" => {
                        self.procesar_texto(&mut value, index, TipoTexto::Pensamiento)?;
                    }
                    "input_json_delta" => {
                        let parcial = value["delta"]["partial_json"]
                            .as_str()
                            .unwrap_or("")
                            .to_string();
                        self.herramientas
                            .entry(index)
                            .or_default()
                            .push_str(&parcial);
                        // No se emite: se acumula hasta content_block_stop.
                        return Ok(Vec::new());
                    }
                    "signature_delta" => {}
                    _ => self.restaurador.json(&mut value),
                }
                salida.push(con_datos(&evento, value)?);
            }
            "content_block_stop" => {
                let index = indice(&value);

                if let Some((mut buffer, tipo_texto)) = self.textos.remove(&index) {
                    let pendiente = buffer.flush();
                    if !pendiente.is_empty() {
                        salida.push(evento_delta_texto(index, tipo_texto, pendiente)?);
                    }
                }

                if let Some(parcial) = self.herramientas.remove(&index) {
                    if !parcial.trim().is_empty() {
                        let mut argumentos: Value =
                            serde_json::from_str(&parcial).map_err(|_| {
                                "los argumentos de herramienta en streaming no forman JSON válido"
                                    .to_string()
                            })?;
                        self.restaurador.json(&mut argumentos);
                        let restaurado =
                            serde_json::to_string(&argumentos).map_err(|e| e.to_string())?;
                        salida.push(evento_delta_json(index, restaurado)?);
                    }
                }

                salida.push(con_datos(&evento, value)?);
            }
            "message_stop" => {
                let indices: Vec<u64> = self.textos.keys().copied().collect();
                for index in indices {
                    if let Some((mut buffer, tipo_texto)) = self.textos.remove(&index) {
                        let pendiente = buffer.flush();
                        if !pendiente.is_empty() {
                            salida.push(evento_delta_texto(index, tipo_texto, pendiente)?);
                        }
                    }
                }
                if !self.herramientas.is_empty() {
                    return Err(
                        "el stream terminó con argumentos de herramienta incompletos".into(),
                    );
                }
                salida.push(con_datos(&evento, value)?);
            }
            _ => {
                self.restaurador.json(&mut value);
                salida.push(con_datos(&evento, value)?);
            }
        }

        Ok(salida)
    }

    pub fn terminar(&mut self) -> Result<Vec<EventoSse>, String> {
        let mut salida = Vec::new();
        for (index, (mut buffer, tipo_texto)) in self.textos.drain() {
            let pendiente = buffer.flush();
            if !pendiente.is_empty() {
                salida.push(evento_delta_texto(index, tipo_texto, pendiente)?);
            }
        }
        if !self.herramientas.is_empty() {
            return Err("el stream terminó con argumentos de herramienta incompletos".into());
        }
        Ok(salida)
    }

    fn procesar_texto(
        &mut self,
        value: &mut Value,
        index: u64,
        tipo: TipoTexto,
    ) -> Result<(), String> {
        if !self.textos.contains_key(&index) {
            let buffer = self.restaurador.buffer();
            self.textos.insert(index, (buffer, tipo));
        }
        let (buffer, _) = self
            .textos
            .get_mut(&index)
            .ok_or_else(|| "bloque de texto desconocido".to_string())?;
        let campo = tipo.campo();
        if let Some(texto) = value["delta"][campo].as_str() {
            let restaurado = buffer.empujar(texto);
            value["delta"][campo] = Value::String(restaurado);
        }
        Ok(())
    }
}

fn indice(value: &Value) -> u64 {
    value.get("index").and_then(Value::as_u64).unwrap_or(0)
}

fn con_datos(evento: &EventoSse, value: Value) -> Result<EventoSse, String> {
    Ok(EventoSse {
        evento: evento.evento.clone(),
        datos: serde_json::to_string(&value).map_err(|e| e.to_string())?,
    })
}

fn evento_delta_texto(index: u64, tipo: TipoTexto, texto: String) -> Result<EventoSse, String> {
    let mut delta = serde_json::Map::new();
    delta.insert("type".into(), Value::String(tipo.delta_type().into()));
    delta.insert(tipo.campo().into(), Value::String(texto));
    let value = json!({
        "type": "content_block_delta",
        "index": index,
        "delta": delta
    });
    Ok(EventoSse {
        evento: Some("content_block_delta".into()),
        datos: serde_json::to_string(&value).map_err(|e| e.to_string())?,
    })
}

fn evento_delta_json(index: u64, parcial: String) -> Result<EventoSse, String> {
    let value = json!({
        "type": "content_block_delta",
        "index": index,
        "delta": {"type": "input_json_delta", "partial_json": parcial}
    });
    Ok(EventoSse {
        evento: Some("content_block_delta".into()),
        datos: serde_json::to_string(&value).map_err(|e| e.to_string())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::sse::LectorSse;

    fn restaurador() -> Restaurador {
        Restaurador::de_pares(vec![
            ("<<EMAIL_1>>".into(), "maria@example.com".into()),
            (
                "Marta Ruiz".into(),
                "María \"La Jefa\" López\nSegunda línea".into(),
            ),
        ])
    }

    fn procesar_todo(flujo: &mut FlujoAnthropic, crudo: &[u8], cortes: &[usize]) -> Vec<EventoSse> {
        let mut lector = LectorSse::default();
        let mut salida = Vec::new();
        let mut anterior = 0usize;
        for corte in cortes {
            let mut eventos = lector.push(&crudo[anterior..*corte]);
            anterior = *corte;
            for evento in eventos.drain(..) {
                salida.extend(flujo.procesar(evento).unwrap());
            }
        }
        let mut eventos = lector.push(&crudo[anterior..]);
        for evento in eventos.drain(..) {
            salida.extend(flujo.procesar(evento).unwrap());
        }
        if let Some(evento) = lector.finish() {
            salida.extend(flujo.procesar(evento).unwrap());
        }
        salida.extend(flujo.terminar().unwrap());
        salida
    }

    fn texto_sse() -> Vec<u8> {
        let eventos = [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hola <<EMA"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"IL_1>> y Marta Ru"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"iz!"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_stop"}),
        ];
        let mut crudo = String::new();
        for evento in eventos {
            crudo.push_str(&format!(
                "event: {}\ndata: {}\n\n",
                evento["type"].as_str().unwrap(),
                evento
            ));
        }
        crudo.into_bytes()
    }

    fn texto_de(salida: &[EventoSse]) -> String {
        salida
            .iter()
            .filter_map(|e| serde_json::from_str::<Value>(&e.datos).ok())
            .filter_map(|v| v["delta"]["text"].as_str().map(str::to_string))
            .collect()
    }

    #[test]
    fn propiedad_cualquier_particion_del_stream() {
        let crudo = texto_sse();
        let referencia = {
            let mut flujo = FlujoAnthropic::new(restaurador());
            procesar_todo(&mut flujo, &crudo, &[0])
        };

        for corte in 0..=crudo.len() {
            let mut flujo = FlujoAnthropic::new(restaurador());
            let salida = procesar_todo(&mut flujo, &crudo, &[corte]);
            assert_eq!(salida, referencia, "corte en {corte}");
        }
        assert_eq!(
            texto_de(&referencia),
            "Hola maria@example.com y María \"La Jefa\" López\nSegunda línea!"
        );
    }

    #[test]
    fn herramienta_con_comillas_saltos_y_unicode() {
        let eventos = [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"x","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"nombre\":\"Marta Ru"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"iz\"}"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_stop"}),
        ];
        let mut flujo = FlujoAnthropic::new(restaurador());
        let mut salida = Vec::new();
        for evento in eventos {
            let sse = EventoSse {
                evento: Some(evento["type"].as_str().unwrap().to_string()),
                datos: evento.to_string(),
            };
            salida.extend(flujo.procesar(sse).unwrap());
        }
        salida.extend(flujo.terminar().unwrap());

        let argumentos: Vec<Value> = salida
            .iter()
            .filter_map(|e| serde_json::from_str::<Value>(&e.datos).ok())
            .filter(|v| v["delta"]["type"] == "input_json_delta")
            .map(|v| serde_json::from_str(v["delta"]["partial_json"].as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(
            argumentos,
            vec![json!({"nombre": "María \"La Jefa\" López\nSegunda línea"})]
        );
    }

    #[test]
    fn stream_truncado_con_herramienta_incompleta_falla() {
        let mut flujo = FlujoAnthropic::new(restaurador());
        let evento = EventoSse {
            evento: Some("content_block_start".into()),
            datos: json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"x","input":{}}})
                .to_string(),
        };
        flujo.procesar(evento).unwrap();
        let evento = EventoSse {
            evento: Some("content_block_delta".into()),
            datos: json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"a\":\"Marta Ru"}})
                .to_string(),
        };
        flujo.procesar(evento).unwrap();
        assert!(flujo.terminar().is_err());
    }
}
