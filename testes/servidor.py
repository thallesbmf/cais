"""Um Claude de mentira para os testes: responde como a API, aos pedacos, conforme o que a pergunta diz.

Uso: servidor.py PORTA REGISTRO. O registro guarda, por pedido, o que o Cais mandou; a ultima foto fica em REGISTRO.jpg.
"""
import base64
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORTA, REGISTRO = int(sys.argv[1]), sys.argv[2]
USOS = [
    ("abre", "abrir_app", {"nome": "Notepad"}),
    ("fecha", "janela", {"nome": "notepad", "acao": "fechar"}),
    ("tela", "ver_tela", {}),
    ("lembra", "lembrete", {"minutos": 0.12, "texto": "beber agua"}),
    ("ocupa", "ocupa_espaco", {"caminho": "C:\\Windows\\Logs"}),
]
LONGA = "Um farol avisa os barcos onde fica a costa. A luz gira, e cada farol tem o seu ritmo. Assim quem navega sabe qual deles esta vendo, mesmo de noite e com chuva."


def resposta(mensagens):
    ultima = mensagens[-1]["content"]
    for b in ultima:
        if b["type"] == "tool_result":
            texto = " ".join(p["text"] for p in b["content"] if p["type"] == "text")
            foto = [p for p in b["content"] if p["type"] == "image"]
            if b.get("is_error"):
                return [("text", "Tudo bem, nao fiz nada.")]
            if foto:
                return [("text", "Estou vendo a sua tela. O botao fica no canto de cima, a direita.")]
            return [("text", "Pronto! " + texto[:80])]
    pergunta = ultima[-1]["text"].lower()
    for palavra, nome, args in USOS:
        if palavra in pergunta:
            return [("thinking", ""), ("tool_use", (nome, args))]
    return [("text", LONGA)]


class Claude(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def evento(self, j):
        b = f"event: {j['type']}\ndata: {json.dumps(j)}\n\n".encode()
        self.wfile.write(f"{len(b):x}\r\n".encode() + b + b"\r\n")
        self.wfile.flush()

    def do_POST(self):
        corpo = json.loads(self.rfile.read(int(self.headers["content-length"])))
        m = corpo["messages"]
        tipos = [b["type"] for x in m for b in x["content"]]
        imagens = [p["source"]["data"] for x in m for b in x["content"] if b["type"] == "tool_result" for p in b["content"] if p["type"] == "image"]
        fotos = [len(i) for i in imagens]
        if imagens:
            with open(REGISTRO + ".jpg", "wb") as f:
                f.write(base64.b64decode(imagens[-1]))
        with open(REGISTRO, "a", encoding="utf8") as f:
            print(json.dumps({"modelo": corpo["model"], "chave": self.headers["x-api-key"][:8], "versao": self.headers["anthropic-version"], "mensagens": len(m), "tipos": tipos, "fotos": fotos, "ultima": json.dumps(m[-1], ensure_ascii=False)[:300]}, ensure_ascii=False), file=f)
        self.send_response(200)
        self.send_header("content-type", "text/event-stream; charset=utf-8")
        self.send_header("transfer-encoding", "chunked")
        self.end_headers()
        time.sleep(1.6)
        self.evento({"type": "message_start", "message": {"id": "msg_1", "role": "assistant", "content": []}})
        parou = "end_turn"
        for i, (tipo, v) in enumerate(resposta(m)):
            if tipo == "thinking":
                self.evento({"type": "content_block_start", "index": i, "content_block": {"type": "thinking", "thinking": "", "signature": ""}})
                self.evento({"type": "content_block_delta", "index": i, "delta": {"type": "signature_delta", "signature": "selo-de-teste"}})
            elif tipo == "tool_use":
                parou = "tool_use"
                self.evento({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": f"toolu_{len(m)}", "name": v[0], "input": {}}})
                s = json.dumps(v[1])
                for k in range(0, len(s), 7):
                    self.evento({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": s[k : k + 7]}})
            else:
                self.evento({"type": "content_block_start", "index": i, "content_block": {"type": "text", "text": ""}})
                for p in v.split(" "):
                    self.evento({"type": "content_block_delta", "index": i, "delta": {"type": "text_delta", "text": p + " "}})
                    time.sleep(0.05)
            self.evento({"type": "content_block_stop", "index": i})
        self.evento({"type": "message_delta", "delta": {"stop_reason": parou, "stop_sequence": None}, "usage": {"output_tokens": 9}})
        self.evento({"type": "message_stop"})
        self.wfile.write(b"0\r\n\r\n")


ThreadingHTTPServer(("127.0.0.1", PORTA), Claude).serve_forever()
