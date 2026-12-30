# Rapina Remote Support: cliente Windows

Versão personalizada do [RustDesk](https://github.com/rustdesk/rustdesk) 1.5.5 para a Rapina, distribuída sob a mesma licença, AGPL-3.0 (veja `LICENCE`). O projeto não é afiliado à Purslane Tech Pte. Ltd. nem endossado por ela.

## O que muda em relação ao RustDesk

| Item | Onde |
| --- | --- |
| Nome, link `rapina://`, servidores fixos e opções embutidas | `src/rapina.rs` |
| Dados do servidor | `rapina/config.json` |
| Autoridade certificadora do servidor | `rapina/ac.crt`, usado em `src/hbbs_http/http_client.rs` |
| Ícones e logotipo | `rapina/branding/` (rode `gerar.sh` depois de trocar os SVG) |
| Cores e fonte Roboto | `flutter/lib/common.dart`, `flutter/pubspec.yaml` |
| Login do técnico na tela inicial | `flutter/lib/common/widgets/rapina_tecnico.dart` |
| Token do login fora do servidor de comunicação | `Client::start` em `src/client.rs` |
| Conexão autorizada pelo servidor antes do pedido de acesso | `pedir_conexao` e `conferir_conexao` em `src/rapina.rs`; `Client::start` e `check_rapina` |
| Conversa do chat gravada no painel | `post_chat_audit` em `src/server/connection.rs`, aviso em `flutter/lib/common/widgets/chat_page.dart` |
| Resumo e programação ao encerrar | `flutter/lib/common/widgets/rapina_encerramento.dart`; imagens em `imagem` de `src/rapina.rs` |
| Conversa iniciada pelo cliente | `flutter/lib/common/widgets/rapina_conversa.dart`, com o botão em `desktop_home_page.dart`; anexos em `rapina_imagens.dart` |
| Tela inicial, "Sobre" e instalação | `flutter/lib/desktop/pages/` |
| Atalhos, serviço e registro do Windows | `src/platform/windows.rs` |
| Atualização automática | `src/rapina_atualizacao.rs`; situação no "Sobre" em `flutter/lib/common/widgets/rapina_atualizacao.dart` |
| Senha Atual aplicada pelo RapinaUpdater | `src/rapina_senha.rs`, avisado por `src/hbbs_http/sync.rs`; execução como a pessoa logada em `src/platform/windows.rs` |
| Instalador MSI | `res/msi/`, com textos em `Package/Language/Package.pt-br.wxl`; geração e teste em `rapina/*.ps1` |
| Senha permanente pedida na instalação | Tela em `res/msi/Package/UI/SenhaDlg.wxs`, regras em `res/msi/CustomActions/Senha.cpp`; gravada por `senha_do_instalador` em `src/rapina.rs` |
| Compilação | `.github/workflows/rapina-windows.yml` |

Removidos ou desligados: atualizador do RustDesk, configuração de servidor pelo nome do executável, `custom.txt` externo, modo privacidade, ocultação da janela de sessão, driver de impressora e monitor virtual.

## Como compilar

1. Crie o segredo `RAPINA_ATUALIZACAO_CHAVE_PRIVADA` em **Settings > Secrets and variables > Actions > Secrets**. É uma chave Ed25519 (PKCS#8 DER em base64), que assina os pacotes de atualização. Sem ela a compilação para.
2. O servidor e a chave pública da Rapina já estão em `rapina/config.json`. Para usar outros sem alterar o código, crie as variáveis `RAPINA_*` em **Settings > Secrets and variables > Actions > Variables**.
3. Envie um commit para o branch `rapina`, ou rode **Actions > Rapina Remote Support (Windows) > Run workflow**.
4. Baixe os artefatos: `RapinaRemoteSupport-instalador-msi`, `RapinaRemoteSupport-windows-x64` (o `.exe` único) e `rapina-atualizacao` (o pacote assinado).

O número da versão fica em `versao`, no `rapina/config.json`, e precisa aumentar a cada entrega. A versão do RustDesk de base (1.5.5) não muda, porque os dois lados da conexão a comparam. O **Run workflow** aceita outro número, para testes.

Uma tag `rapina-v*` também publica o executável e o MSI em **Releases**. Para trocar o servidor, use as variáveis `RAPINA_SERVIDOR`, `RAPINA_RELAY`, `RAPINA_API` e `RAPINA_CHAVE_PUBLICA`.

## Como incorporar uma versão nova do RustDesk

O primeiro commit deste repositório é uma cópia exata do RustDesk 1.5.5 (commit `c8fcee54` do projeto original), sem o histórico anterior. Para fazer o merge de uma versão nova, religue primeiro essa cópia ao histórico original, no branch `rapina`:

```
git remote add upstream https://github.com/rustdesk/rustdesk
git fetch upstream --tags
git replace --graft $(git rev-list --max-parents=0 rapina --) 1.5.5
git merge <tag>
```

Confira os conflitos nos arquivos da tabela e compare o `flutter-build.yml` novo com o nosso workflow (versões de Rust, Flutter e vcpkg).
