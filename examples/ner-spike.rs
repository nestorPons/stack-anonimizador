//! Spike de NER: carga un modelo ONNX, tokeniza y muestra etiquetas por token.
//!
//! `cargo run --features ner --example ner-spike -- <modelo.onnx> <tokenizer.json> <config.json> "texto"`

use tract_onnx::prelude::tract_ndarray::{Array2, Axis};
use tract_onnx::prelude::*;

const MAX_TOKENS: usize = 128;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("uso: ner-spike <modelo> <tokenizer> <config> <texto>");
        return Ok(());
    }
    let (modelo, tokenizer, config, texto) = (&args[1], &args[2], &args[3], &args[4]);

    let tokenizer = tokenizers::Tokenizer::from_file(tokenizer)?;
    let enc = tokenizer.encode(texto.as_str(), true)?;

    println!("texto: {texto}");
    for (tok, off) in enc.get_tokens().iter().zip(enc.get_offsets()) {
        println!("  {tok:?} {off:?}");
    }

    // El tokenizer ya añade [CLS] y [SEP]: no se insertan a mano.
    let todos: Vec<i64> = enc.get_ids().iter().map(|&i| i as i64).collect();
    let real = todos.len().min(MAX_TOKENS);
    let mut entrada = todos[..real].to_vec();
    entrada.resize(MAX_TOKENS, 0);
    let mut mascara = vec![0i64; MAX_TOKENS];
    mascara[..real].fill(1);
    let tipos = vec![0i64; MAX_TOKENS];

    let modelo = tract_onnx::onnx()
        .model_for_path(modelo)?
        .into_optimized()?
        .into_runnable()?;

    let a = |v: Vec<i64>| -> Tensor {
        Array2::from_shape_vec((1, MAX_TOKENS), v)
            .unwrap()
            .into_tensor()
    };
    let inicio = std::time::Instant::now();
    let salida = modelo.run(tvec!(a(entrada).into(), a(mascara).into(), a(tipos).into()))?;
    println!("inferencia: {:?}", inicio.elapsed());
    let logits = salida[0].to_plain_array_view::<f32>()?;
    println!("logits {:?}", logits.shape());

    let cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(config)?)?;
    let id2label = cfg["id2label"].as_object().unwrap();

    for (i, off) in enc.get_offsets().iter().enumerate().take(real) {
        let fila = logits.index_axis(Axis(1), i);
        let (mejor, _) =
            fila.iter().enumerate().fold(
                (0, f32::MIN),
                |acc, (j, &v)| if v > acc.1 { (j, v) } else { acc },
            );
        let etiqueta = id2label
            .get(&mejor.to_string())
            .and_then(|v| v.as_str())
            .unwrap_or("?");
        let valor = texto.get(off.0..off.1).unwrap_or("?");
        println!("  {i:3} {etiqueta:12} {valor:?}");
    }
    Ok(())
}
