//! Personalização do Rapina Remote Support.
//!
//! Tudo o que diferencia este aplicativo do RustDesk no lado Rust sai daqui, para que
//! incorporar versões novas do projeto original continue simples. Os dados do servidor
//! ficam em `rapina/config.json` e são embutidos na compilação.

use hbb_common::{config, log};
use serde_derive::Deserialize;
use std::collections::HashMap;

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
