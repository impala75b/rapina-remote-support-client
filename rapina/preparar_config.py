#!/usr/bin/env python3
"""Completa e valida rapina/config.json antes de compilar.

Variáveis de ambiente opcionais (no GitHub: Settings > Secrets and variables > Actions > Variables):
  RAPINA_SERVIDOR, RAPINA_RELAY, RAPINA_API, RAPINA_CHAVE_PUBLICA, RAPINA_CODIGO_FONTE
Sem uma chave pública válida a compilação para aqui, porque o aplicativo não conectaria.
"""
import base64
import binascii
import json
import os
import pathlib
import re
import ssl
import sys

ARQUIVO = pathlib.Path(__file__).with_name("config.json")
AC = pathlib.Path(__file__).with_name("ac.crt")
CAMPOS = ("servidor", "relay", "api", "chave_publica", "codigo_fonte")
CHAVE_RUSTDESK = "OeVuKk5nlHiXp+APNn0Y3pC1Iwpwn44JGqrQCsWqmBw="


def erros(cfg):
    lista = []
    host = re.compile(r"^[A-Za-z0-9.-]+(:\d+)?$")
    for campo in ("servidor", "relay"):
        if not host.match(cfg.get(campo, "")):
            lista.append(f"{campo}: informe só o nome DNS, sem http://")
    if not cfg.get("api", "").startswith("https://"):
        lista.append("api: precisa começar com https://")
    chave = cfg.get("chave_publica", "")
    try:
        tamanho = len(base64.b64decode(chave, validate=True))
    except (binascii.Error, ValueError):
        tamanho = 0
    if tamanho != 32:
        lista.append("chave_publica: use o conteúdo de id_ed25519.pub (44 caracteres). "
                     "Nunca use id_ed25519, que é a chave privada")
    elif chave == CHAVE_RUSTDESK:
        lista.append("chave_publica: esta é a chave do servidor público do RustDesk")
    fonte = cfg.get("codigo_fonte", "")
    if not fonte.startswith("https://") or "PREENCHER" in fonte:
        lista.append("codigo_fonte: a AGPL exige o endereço público do código")
    return lista


def erros_ac(texto):
    if not texto.strip():
        return []
    if "PRIVATE KEY" in texto:
        return ["ac.crt: contém uma chave privada. Use só o certificado, nunca o ac.key"]
    try:
        ssl.create_default_context(cadata=texto)
    except (ssl.SSLError, ValueError) as erro:
        return [f"ac.crt: certificado inválido ({erro})"]
    return []


def main():
    cfg = json.loads(ARQUIVO.read_text(encoding="utf-8"))
    for campo in CAMPOS:
        valor = os.environ.get("RAPINA_" + campo.upper(), "").strip()
        if valor:
            cfg[campo] = valor
    ac = AC.read_text(encoding="utf-8")
    falhas = erros(cfg) + erros_ac(ac)
    if falhas:
        for falha in falhas:
            print("::error::" + falha)
        return 1
    ARQUIVO.write_text(json.dumps(cfg, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Configuração válida para {cfg['servidor']}")
    if not ac.strip():
        print("::warning::rapina/ac.crt vazio: o aplicativo só fala com a API se o certificado dela for público")
    return 0


if __name__ == "__main__":
    sys.exit(main())
