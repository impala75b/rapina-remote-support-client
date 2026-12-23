# Rapina Remote Support: cliente Windows

Versão personalizada do [RustDesk](https://github.com/rustdesk/rustdesk) 1.5.5 para a Rapina, distribuída sob a mesma licença, AGPL-3.0 (veja `LICENCE`). O projeto não é afiliado à Purslane Tech Pte. Ltd. nem endossado por ela.

## O que muda em relação ao RustDesk

| Item | Onde |
| --- | --- |
| Nome, link `rapina://`, servidores fixos e opções embutidas | `src/rapina.rs` |
| Dados do servidor | `rapina/config.json` |
| Ícones e logotipo | `rapina/branding/` (rode `gerar.sh` depois de trocar os SVG) |
| Cores e fonte Roboto | `flutter/lib/common.dart`, `flutter/pubspec.yaml` |
| Tela inicial, "Sobre" e instalação | `flutter/lib/desktop/pages/` |
| Atalhos, serviço e registro do Windows | `src/platform/windows.rs` |
| Compilação | `.github/workflows/rapina-windows.yml` |

Removidos ou desligados: atualizador do RustDesk, configuração de servidor pelo nome do executável, `custom.txt` externo, modo privacidade, ocultação da janela de sessão, driver de impressora e monitor virtual.

## Como compilar

1. Em **Settings > Secrets and variables > Actions > Variables**, crie `RAPINA_CHAVE_PUBLICA` com o conteúdo de `id_ed25519.pub` do servidor (ou preencha `rapina/config.json`).
2. Envie um commit para o branch `rapina`, ou rode **Actions > Rapina Remote Support (Windows) > Run workflow**.
3. Baixe o artefato `RapinaRemoteSupport-windows-x64`.

Uma tag `rapina-v*` também publica o executável em **Releases**. Para trocar o servidor, use as variáveis `RAPINA_SERVIDOR`, `RAPINA_RELAY` e `RAPINA_API`.

## Como incorporar uma versão nova do RustDesk

O primeiro commit deste repositório é uma cópia exata do RustDesk 1.5.5 (commit `c8fcee54` do projeto original), sem o histórico anterior. Para fazer o merge de uma versão nova, religue primeiro essa cópia ao histórico original, no branch `rapina`:

```
git remote add upstream https://github.com/rustdesk/rustdesk
git fetch upstream --tags
git replace --graft $(git rev-list --max-parents=0 rapina --) 1.5.5
git merge <tag>
```

Confira os conflitos nos arquivos da tabela e compare o `flutter-build.yml` novo com o nosso workflow (versões de Rust, Flutter e vcpkg).
