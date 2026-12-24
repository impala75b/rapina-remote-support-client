//! Personalização do Rapina Remote Support.
//!
//! Tudo o que diferencia este aplicativo do RustDesk no lado Rust sai daqui, para que
//! incorporar versões novas do projeto original continue simples. Os dados do servidor
//! ficam em `rapina/config.json` e são embutidos na compilação.

use base::protos::message::LoginRequest;
use hbb_common::{
    bail,
    config::{self, Config, LocalConfig},
    log, tokio, ResultType,
};
use serde_derive::Deserialize;
use serde_json::json;
use std::{collections::HashMap, time::Duration};

/// Nome interno: executável, serviço do Windows, pasta de instalação e de configuração.
/// O instalador só aceita letras, números, hífen e sublinhado.
pub const APP_NAME: &str = "RapinaRemoteSupport";
/// Nome mostrado às pessoas.
pub const DISPLAY_NAME: &str = "Rapina Remote Support";
/// Protocolo dos links abertos pelo painel (`rapina://ID`).
pub const URI_SCHEME: &str = "rapina";
/// Opção embutida lida pela tela "Sobre".
pub const OPTION_SOURCE_URL: &str = "rapina-codigo-fonte";

const CONFIG_JSON: &str = include_str!("../rapina/config.json");
/// Autoridade certificadora do servidor da Rapina (PEM). Vazio quando o servidor usa um
/// certificado público, como o do Let's Encrypt.
const AC_PEM: &str = include_str!("../rapina/ac.crt");

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RapinaConfig {
    servidor: String,
    relay: String,
    api: String,
    chave_publica: String,
    codigo_fonte: String,
}

/// Certificados aceitos nas chamadas à API, além dos que o sistema já conhece. A verificação de
/// nome e validade continua valendo.
pub fn certificados() -> Vec<reqwest::Certificate> {
    if AC_PEM.trim().is_empty() {
        return Vec::new();
    }
    reqwest::Certificate::from_pem_bundle(AC_PEM.as_bytes()).unwrap_or_else(|err| {
        log::error!("rapina/ac.crt inválido: {err}");
        Vec::new()
    })
}

/// Resposta de `/api/conexao/conferir`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Autorizacao {
    permitido: bool,
    mensagem: Option<String>,
}

/// Começo do erro de um pedido recusado. Tentar de novo sozinho não adianta (`check_if_retry`).
pub const NAO_AUTORIZADO: &str = "Conexão não autorizada";
const ESPERA_AUTORIZACAO: Duration = Duration::from_secs(10);

fn api() -> String {
    crate::get_api_server(
        Config::get_option("api-server"),
        Config::get_option("custom-rendezvous-server"),
    )
}

/// De `id@servidor`, só o ID.
fn so_id(id: &str) -> &str {
    id.split('@').next().unwrap_or_default().trim()
}

/// Lado do técnico: registra na API, com o login dele, o computador e o número sorteado para a
/// sessão. O computador atendido confere esse registro antes de aceitar. Sem login não há o que
/// registrar, e quem decide é o outro lado.
pub async fn pedir_conexao(id: &str, session_id: u64) -> ResultType<()> {
    let token = LocalConfig::get_option("access_token");
    let api = api();
    if token.is_empty() || api.is_empty() {
        return Ok(());
    }
    let cabecalho = format!("Authorization: Bearer {token}");
    let pedido = crate::post_request_with_status(
        format!("{api}/api/conexao/pedir"),
        json!({ "id": so_id(id), "session_id": session_id }).to_string(),
        &cabecalho,
    );
    match tokio::time::timeout(ESPERA_AUTORIZACAO, pedido).await {
        Ok(Ok((status, corpo))) => match recusa(status, &corpo) {
            Some(mensagem) => bail!("{NAO_AUTORIZADO}: {mensagem}"),
            None => Ok(()),
        },
        // O outro lado também pergunta ao servidor e recusa se for o caso.
        Ok(Err(err)) => {
            log::warn!("Pedido de conexão não registrado: {err}");
            Ok(())
        }
        Err(_) => {
            log::warn!("Pedido de conexão não registrado: servidor sem resposta");
            Ok(())
        }
    }
}

/// Mensagem para o técnico quando o servidor recusa o pedido. Falha do servidor não é recusa.
fn recusa(status: u16, corpo: &str) -> Option<String> {
    match status {
        401 => Some("Seu login na Rapina terminou. Saia e entre de novo no aplicativo.".to_owned()),
        400..=499 => Some(
            serde_json::from_str::<serde_json::Value>(corpo)
                .ok()
                .and_then(|v| Some(v.get("error")?.as_str()?.to_owned()))
                .unwrap_or_else(|| "Seu usuário não pode conectar neste computador.".to_owned()),
        ),
        _ => None,
    }
}

/// Lado do computador atendido: só aceita a conexão se o servidor confirmar. O erro é a mensagem
/// que aparece para quem tentou conectar.
pub async fn conferir_conexao(conn_id: i32, lr: &LoginRequest) -> Result<(), String> {
    let api = api();
    let corpo = json!({
        "id": Config::get_id(),
        "uuid": crate::encode64(hbb_common::get_uuid()),
        "conn_id": conn_id,
        "session_id": lr.session_id,
        "peer_id": lr.my_id,
        "peer_name": lr.my_name,
        "nonce": uuid::Uuid::new_v4().to_string(),
    });
    let pergunta = crate::post_request_with_status(
        format!("{api}/api/conexao/conferir"),
        corpo.to_string(),
        "",
    );
    match tokio::time::timeout(ESPERA_AUTORIZACAO, pergunta).await {
        Ok(Ok((status, corpo))) => decisao(status, &corpo),
        Ok(Err(err)) => {
            log::error!("Autorização da conexão: {err}");
            Err(SEM_CONFIRMACAO.to_owned())
        }
        Err(_) => Err(SEM_CONFIRMACAO.to_owned()),
    }
}

const SEM_CONFIRMACAO: &str = "O outro computador não conseguiu confirmar a autorização no servidor da Rapina. Confira nele a internet, a data e a hora, e tente de novo.";

fn decisao(status: u16, corpo: &str) -> Result<(), String> {
    if status != 200 {
        log::error!("Autorização da conexão: resposta {status}");
        return Err(SEM_CONFIRMACAO.to_owned());
    }
    match serde_json::from_str::<Autorizacao>(corpo) {
        Ok(a) if a.permitido => Ok(()),
        Ok(a) => Err(a
            .mensagem
            .unwrap_or_else(|| "Conexão não autorizada pela Rapina.".to_owned())),
        Err(_) => Err(SEM_CONFIRMACAO.to_owned()),
    }
}

fn insert(map: &mut HashMap<String, String>, options: &[(&str, &str)]) {
    for (key, value) in options {
        if !value.is_empty() {
            map.insert((*key).to_owned(), (*value).to_owned());
        }
    }
}

/// Aplica nome, servidores e opções. Precisa rodar antes de qualquer leitura de configuração,
/// porque o nome do aplicativo define a pasta onde ela fica.
pub fn apply() {
    if let Ok(mut name) = config::APP_NAME.write() {
        *name = APP_NAME.to_owned();
    }
    let cfg: RapinaConfig = match serde_json::from_str(CONFIG_JSON) {
        Ok(cfg) => cfg,
        Err(err) => {
            log::error!("rapina/config.json inválido: {err}");
            return;
        }
    };

    // Fixas: a pessoa não consegue trocar pela tela nem por linha de comando.
    if let Ok(mut map) = config::OVERWRITE_SETTINGS.write() {
        insert(
            &mut map,
            &[
                ("custom-rendezvous-server", &cfg.servidor),
                ("relay-server", &cfg.relay),
                ("api-server", &cfg.api),
                ("key", &cfg.chave_publica),
                // O atualizador original baixaria o RustDesk. O da Rapina entra na Fase 7.
                ("allow-auto-update", "N"),
                // Sessão remota sempre visível para quem está no computador.
                ("allow-hide-cm", "N"),
                // O modo privacidade esconde do cliente o que o técnico faz.
                ("enable-privacy-mode", "N"),
            ],
        );
    }
    if let Ok(mut map) = config::OVERWRITE_LOCAL_SETTINGS.write() {
        insert(
            &mut map,
            &[
                ("enable-check-update", "N"),
                // As telas usam o mesmo cliente HTTP do serviço, que conhece o ac.crt.
                ("enable-flutter-http-on-rust", "Y"),
                // O catálogo de computadores fica no painel.
                ("disable-group-panel", "Y"),
                // Ao encerrar, o técnico escreve o resumo e o que vai para a programação.
                ("allow-ask-for-note", "Y"),
            ],
        );
    }

    // Padrões: valem até a pessoa mudar.
    if let Ok(mut map) = config::DEFAULT_SETTINGS.write() {
        // Acesso assistido: o cliente autoriza cada conexão na tela.
        insert(&mut map, &[("approve-mode", "click")]);
    }
    if let Ok(mut map) = config::DEFAULT_LOCAL_SETTINGS.write() {
        insert(&mut map, &[("lang", "pt-br")]);
    }

    if let Ok(mut map) = config::BUILTIN_SETTINGS.write() {
        insert(
            &mut map,
            &[
                ("hide-server-settings", "Y"),
                ("hide-websocket-settings", "Y"),
                ("hide-remote-printer-settings", "Y"),
                // A atribuição ao RustDesk fica na tela "Sobre".
                ("hide-powered-by-me", "Y"),
                (OPTION_SOURCE_URL, &cfg.codigo_fonte),
            ],
        );
    }
    if let Ok(mut map) = config::HARD_SETTINGS.write() {
        // O login do técnico fica ligado; a agenda de endereços, não: os clientes estão no painel.
        insert(&mut map, &[("disable-ab", "Y")]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::config::{Config, LocalConfig};

    #[test]
    fn config_embutida_e_valida() {
        let cfg: RapinaConfig = serde_json::from_str(CONFIG_JSON).unwrap();
        assert!(!cfg.servidor.is_empty());
        assert!(cfg.api.starts_with("https://"));
    }

    #[test]
    fn certificado_embutido_e_valido() {
        assert_eq!(certificados().is_empty(), AC_PEM.trim().is_empty());
    }

    #[test]
    fn so_aceita_com_confirmacao_do_servidor() {
        assert!(decisao(200, r#"{"permitido":true,"motivo":null,"mensagem":null}"#).is_ok());
        assert_eq!(
            decisao(200, r#"{"permitido":false,"motivo":"X","mensagem":"Entre"}"#),
            Err("Entre".to_owned())
        );
        for (status, corpo) in [(200, "{}"), (200, ""), (200, "<html>"), (403, ""), (502, "x")] {
            assert!(decisao(status, corpo).is_err(), "{status} {corpo}");
        }
    }

    #[test]
    fn recusa_do_pedido_vira_mensagem() {
        assert_eq!(recusa(200, ""), None);
        assert_eq!(recusa(503, ""), None);
        assert!(recusa(401, "").unwrap().contains("login"));
        assert_eq!(recusa(409, r#"{"error":"Bloqueado"}"#).unwrap(), "Bloqueado");
        assert!(recusa(403, "").is_some());
        assert_eq!(so_id("123456789@servidor"), "123456789");
    }

    #[test]
    fn nome_interno_aceito_pelo_instalador() {
        assert!(APP_NAME
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    }

    // Muda o nome do aplicativo no processo inteiro, o que troca a pasta de configuração usada
    // pelos outros testes. Rode à parte: cargo test ... rapina:: -- --include-ignored
    #[test]
    #[ignore]
    fn aplica_nome_servidor_e_opcoes() {
        apply();
        let cfg: RapinaConfig = serde_json::from_str(CONFIG_JSON).unwrap();
        assert_eq!(crate::get_app_name(), APP_NAME);
        assert_eq!(crate::get_uri_prefix(), "rapina://");
        assert!(crate::is_empty_uni_link("rapina://"));
        assert_eq!(Config::get_rendezvous_servers(), vec![cfg.servidor.clone()]);
        // Trocar o servidor pela configuração não tem efeito.
        Config::set_option("custom-rendezvous-server".into(), "outro.exemplo".into());
        assert_eq!(Config::get_option("custom-rendezvous-server"), cfg.servidor);
        assert_eq!(Config::get_option("api-server"), cfg.api);
        assert_eq!(Config::get_option("approve-mode"), "click");
        assert_eq!(LocalConfig::get_option("lang"), "pt-br");
        // Login do técnico ligado, sem agenda nem catálogo.
        assert!(!config::is_disable_account());
        assert!(config::is_disable_ab());
        assert_eq!(LocalConfig::get_option("disable-group-panel"), "Y");
        assert_eq!(
            crate::lang::translate("About RustDesk".to_owned()),
            format!("Sobre {DISPLAY_NAME}")
        );
    }
}
