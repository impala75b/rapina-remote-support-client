#!/usr/bin/env python3
"""Completa e valida rapina/config.json antes de compilar.

Variáveis de ambiente opcionais (no GitHub: Settings > Secrets and variables > Actions > Variables):
  RAPINA_SERVIDOR, RAPINA_RELAY, RAPINA_API, RAPINA_CHAVE_PUBLICA, RAPINA_CODIGO_FONTE
A RAPINA_VERSAO vem do campo de versão do Run workflow.
A RAPINA_CHAVE_ATUALIZACAO é calculada pelo próprio workflow, a partir da chave privada.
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
CAMPOS = ("servidor", "relay", "api", "chave_publica", "codigo_fonte", "versao",
          "chave_atualizacao")
CHAVE_RUSTDESK = "OeVuKk5nlHiXp+APNn0Y3pC1Iwpwn44JGqrQCsWqmBw="


def bytes_da_chave(chave):
    try:
        return len(base64.b64decode(chave, validate=True))
    except (binascii.Error, ValueError):
        return 0


def erros(cfg):
    lista = []
    host = re.compile(r"^[A-Za-z0-9.-]+(:\d+)?$")
    for campo in ("servidor", "relay"):
        if not host.match(cfg.get(campo, "")):
            lista.append(f"{campo}: informe só o nome DNS, sem http://")
    if not cfg.get("api", "").startswith("https://"):
        lista.append("api: precisa começar com https://")
    chave = cfg.get("chave_publica", "")
    if bytes_da_chave(chave) != 32:
        lista.append("chave_publica: use o conteúdo de id_ed25519.pub (44 caracteres). "
                     "Nunca use id_ed25519, que é a chave privada")
    elif chave == CHAVE_RUSTDESK:
        lista.append("chave_publica: esta é a chave do servidor público do RustDesk")
    fonte = cfg.get("codigo_fonte", "")
    if not fonte.startswith("https://") or "PREENCHER" in fonte:
        lista.append("codigo_fonte: a AGPL exige o endereço público do código")
    # Os limites são do Windows Installer.
    versao = re.match(r"^(\d+)\.(\d+)\.(\d+)$", cfg.get("versao", ""))
    if not versao or any(int(n) > m for n, m in zip(versao.groups(), (255, 255, 65535))):
        lista.append("versao: use três números, como 0.9.0")
    if bytes_da_chave(cfg.get("chave_atualizacao", "")) != 32:
        lista.append("chave_atualizacao: ausente ou inválida")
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
    print(f"Configuração válida para {cfg['servidor']}, versão {cfg['versao']}")
    if not ac.strip():
        print("::warning::rapina/ac.crt vazio: o aplicativo só fala com a API se o certificado dela for público")
    return 0


if __name__ == "__main__":
    sys.exit(main())
