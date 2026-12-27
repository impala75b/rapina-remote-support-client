#!/usr/bin/env bash
# Monta e assina o pacote de atualização. A chave privada (Ed25519, PKCS#8 em base64) vem em CHAVE_PRIVADA.
#   assinar_atualizacao.sh --publica          mostra a chave pública correspondente
#   assinar_atualizacao.sh <pasta> <versão>   grava atualizacao.json e atualizacao.sig ao lado do .msi
set -euo pipefail
umask 077

if [[ -z "${CHAVE_PRIVADA:-}" ]]; then
  echo "::error::Falta o segredo RAPINA_ATUALIZACAO_CHAVE_PRIVADA. Crie em Settings > Secrets and variables > Actions > Secrets. O valor é mostrado pelo gerar-chave-atualizacao.sh, no servidor." >&2
  exit 1
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
if ! tr -d '[:space:]' <<< "$CHAVE_PRIVADA" | base64 -d > "$TMP/chave.der" 2>/dev/null ||
   ! openssl pkey -inform DER -in "$TMP/chave.der" -pubout -outform DER -out "$TMP/publica.der" 2>/dev/null ||
   [[ "$(stat -c %s "$TMP/publica.der")" != 44 ]]; then
  echo "::error::O segredo RAPINA_ATUALIZACAO_CHAVE_PRIVADA não é a chave mostrada pelo gerar-chave-atualizacao.sh. Copie a linha inteira." >&2
  exit 1
fi

if [[ "${1:-}" == --publica ]]; then
  tail -c 32 "$TMP/publica.der" | base64 -w0
  exit
fi

PASTA="$1"
VERSAO="$2"
MSI=("$PASTA"/*.msi)
[[ ${#MSI[@]} == 1 && -s "${MSI[0]}" ]] || { echo "::error::Esperava um .msi em $PASTA" >&2; exit 1; }
printf '{"produto":"RapinaRemoteSupport","versao":"%s","plataforma":"windows-x64","arquivo":"%s","tamanho":%s,"sha256":"%s"}' \
  "$VERSAO" "$(basename "${MSI[0]}")" "$(stat -c %s "${MSI[0]}")" "$(sha256sum "${MSI[0]}" | cut -d' ' -f1)" \
  > "$PASTA/atualizacao.json"
openssl pkeyutl -sign -rawin -inkey "$TMP/chave.der" -keyform DER -in "$PASTA/atualizacao.json" -out "$TMP/assinatura"
openssl pkeyutl -verify -rawin -pubin -inkey "$TMP/publica.der" -keyform DER \
  -in "$PASTA/atualizacao.json" -sigfile "$TMP/assinatura" > /dev/null
base64 -w0 "$TMP/assinatura" > "$PASTA/atualizacao.sig"
chmod 644 "$PASTA"/atualizacao.*
echo "Pacote da versão $VERSAO assinado"
