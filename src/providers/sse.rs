//! Parser SSE incremental, independiente del proveedor.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoSse {
    pub evento: Option<String>,
    pub datos: String,
}

#[derive(Debug, Default)]
pub struct LectorSse {
    buffer: Vec<u8>,
}

impl LectorSse {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<EventoSse> {
        self.buffer.extend_from_slice(chunk);
        let mut eventos = Vec::new();
        while let Some(fin) = fin_de_evento(&self.buffer) {
            let bloque: Vec<u8> = self.buffer.drain(..fin).collect();
            if let Some(evento) = parsear(&bloque) {
                eventos.push(evento);
            }
        }
        eventos
    }

    pub fn finish(&mut self) -> Option<EventoSse> {
        if self.buffer.is_empty() {
            return None;
        }
        let bloque = std::mem::take(&mut self.buffer);
        parsear(&bloque)
    }
}

pub fn serializar(evento: &EventoSse) -> Vec<u8> {
    let mut salida = String::new();
    if let Some(nombre) = &evento.evento {
        salida.push_str("event: ");
        salida.push_str(nombre);
        salida.push('\n');
    }
    if !evento.datos.is_empty() {
        for linea in evento.datos.split('\n') {
            salida.push_str("data: ");
            salida.push_str(linea);
            salida.push('\n');
        }
    }
    salida.push('\n');
    salida.into_bytes()
}

/// Busca el final de un evento (línea vacía) y devuelve el índice posterior.
fn fin_de_evento(buffer: &[u8]) -> Option<usize> {
    let mut inicio_linea = 0usize;
    for (i, byte) in buffer.iter().enumerate() {
        if *byte == b'\n' {
            let mut linea = &buffer[inicio_linea..i];
            if let Some((b'\r', resto)) = linea.split_last() {
                linea = resto;
            }
            if linea.is_empty() {
                return Some(i + 1);
            }
            inicio_linea = i + 1;
        }
    }
    None
}

fn parsear(bloque: &[u8]) -> Option<EventoSse> {
    let texto = std::str::from_utf8(bloque).ok()?;
    if texto.trim().is_empty() {
        return None;
    }

    let mut evento = None;
    let mut datos = String::new();
    for linea in texto.split('\n') {
        let linea = linea.strip_suffix('\r').unwrap_or(linea);
        if linea.starts_with(':') {
            continue;
        }
        if let Some(valor) = linea.strip_prefix("event:") {
            evento = Some(valor.trim().to_string());
        } else if let Some(valor) = linea.strip_prefix("data:") {
            let valor = valor.strip_prefix(' ').unwrap_or(valor);
            if !datos.is_empty() {
                datos.push('\n');
            }
            datos.push_str(valor);
        }
    }

    if evento.is_none() && datos.is_empty() {
        return None;
    }
    Some(EventoSse { evento, datos })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_eventos_completos() {
        let mut lector = LectorSse::default();
        let eventos = lector.push(b"event: ping\ndata: {\"a\":1}\n\ndata: {\"b\":2}\n\n");
        assert_eq!(
            eventos,
            vec![
                EventoSse {
                    evento: Some("ping".into()),
                    datos: "{\"a\":1}".into()
                },
                EventoSse {
                    evento: None,
                    datos: "{\"b\":2}".into()
                }
            ]
        );
    }

    #[test]
    fn soporta_crlf_y_comentarios() {
        let mut lector = LectorSse::default();
        let eventos = lector.push(b": comentario\r\nevent: x\r\ndata: hola\r\n\r\n");
        assert_eq!(
            eventos,
            vec![EventoSse {
                evento: Some("x".into()),
                datos: "hola".into()
            }]
        );
    }

    #[test]
    fn propiedad_cualquier_particion() {
        let crudo = b"event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hola\"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        let mut esperados = LectorSse::default();
        let esperados = esperados.push(crudo);

        for corte in 0..=crudo.len() {
            let mut lector = LectorSse::default();
            let mut obtenidos = Vec::new();
            obtenidos.extend(lector.push(&crudo[..corte]));
            obtenidos.extend(lector.push(&crudo[corte..]));
            if let Some(resto) = lector.finish() {
                obtenidos.push(resto);
            }
            assert_eq!(obtenidos, esperados, "corte en {corte}");
        }
    }

    #[test]
    fn serializa_multiples_lineas_de_datos() {
        let evento = EventoSse {
            evento: Some("x".into()),
            datos: "linea1\nlinea2".into(),
        };
        assert_eq!(
            String::from_utf8(serializar(&evento)).unwrap(),
            "event: x\ndata: linea1\ndata: linea2\n\n"
        );
    }
}
