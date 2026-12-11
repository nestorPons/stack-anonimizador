#!/usr/bin/env python3
"""LLM falso para inspeccionar lo que el anonimizador envía al modelo.

Uso:
    python3 scripts/llm-falso.py [puerto]

Escucha en 127.0.0.1, imprime cada petición recibida y devuelve una respuesta
válida que repite el primer seudónimo encontrado (<<TIPO_N>>), para comprobar
también la restauración de vuelta.
"""

import json
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PUERTO = int(sys.argv[1]) if len(sys.argv) > 1 else 9999
SEUDONIMO = re.compile(r"<<[A-Z]+_\d+>>")


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        longitud = int(self.headers.get("content-length", 0))
        cuerpo = self.rfile.read(longitud).decode("utf-8", "replace")

        print("\n" + "─" * 72)
        print(f"{self.command} {self.path}")
        try:
            print(json.dumps(json.loads(cuerpo), indent=2, ensure_ascii=False))
        except json.JSONDecodeError:
            print(cuerpo)
        print("─" * 72, flush=True)

        encontrado = SEUDONIMO.search(cuerpo)
        seudonimo = encontrado.group(0) if encontrado else "sin datos personales"

        if self.path.startswith("/v1/chat/completions"):
            respuesta = {
                "id": "chatcmpl-falso",
                "object": "chat.completion",
                "created": 0,
                "model": "modelo-falso",
                "choices": [
                    {
                        "index": 0,
                        "message": {
                            "role": "assistant",
                            "content": f"Recibido: {seudonimo}",
                        },
                        "finish_reason": "stop",
                    }
                ],
            }
        else:
            respuesta = {
                "id": "msg_falso",
                "type": "message",
                "role": "assistant",
                "content": [{"type": "text", "text": f"Recibido: {seudonimo}"}],
                "stop_reason": "end_turn",
            }

        datos = json.dumps(respuesta).encode("utf-8")
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(datos)))
        self.end_headers()
        self.wfile.write(datos)

    def do_GET(self):
        self.send_response(200)
        self.send_header("content-type", "text/plain")
        self.end_headers()
        self.wfile.write(b"ok")

    # Silencia el log por defecto: solo interesa el cuerpo.
    def log_message(self, *args):
        pass


print(f"LLM falso escuchando en http://127.0.0.1:{PUERTO}", flush=True)
ThreadingHTTPServer(("127.0.0.1", PUERTO), Handler).serve_forever()
