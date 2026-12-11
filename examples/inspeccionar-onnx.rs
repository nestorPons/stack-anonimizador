//! Utilidad de diagnóstico: muestra las entradas y salidas de un modelo ONNX.
//!
//! `cargo run --features ner --example inspeccionar-onnx -- <modelo.onnx>`

use tract_onnx::prelude::*;

fn main() -> TractResult<()> {
    let ruta = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "modelo.onnx".to_string());

    let modelo = tract_onnx::onnx().model_for_path(&ruta)?;

    println!("entradas:");
    for entrada in &modelo.inputs {
        let nodo = &modelo.nodes[entrada.node];
        println!("  {} {:?}", nodo.name, nodo.outputs[entrada.slot].fact);
    }
    println!("salidas:");
    for salida in &modelo.outputs {
        let nodo = &modelo.nodes[salida.node];
        println!("  {} {:?}", nodo.name, nodo.outputs[salida.slot].fact);
    }
    Ok(())
}
