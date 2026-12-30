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
    /// Versão do aplicativo da Rapina. A `crate::VERSION` é a do RustDesk de base, que os dois lados
    /// da conexão comparam, e por isso não muda.
    versao: String,
    /// Chave pública Ed25519 que confere os pacotes de atualização.
    chave_atualizacao: String,
}

lazy_static::lazy_static! {
    static ref CONFIG: RapinaConfig = serde_json::from_str(CONFIG_JSON).unwrap_or_else(|err| {
        log::error!("rapina/config.json inválido: {err}");
        Default::default()
    });
}

pub fn versao() -> &'static str {
    &CONFIG.versao
}

pub(crate) fn chave_atualizacao() -> &'static str {
    &CONFIG.chave_atualizacao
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

/// Há um técnico logado neste computador.
pub fn tecnico_logado() -> bool {
    !LocalConfig::get_option("access_token").is_empty()
}

/// A janela está sendo desenhada sem a placa de vídeo, o que não aceita texturas. Quem decide é o
/// executável (`runner/desenho_simples.cpp`), antes de abrir a janela.
pub fn desenho_simples() -> bool {
    std::env::var_os("RAPINA_DESENHO_SIMPLES").is_some()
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

pub(crate) fn api() -> String {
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

/// Lado maior e tamanho a partir dos quais a imagem é reduzida. O texto da tela continua legível, e o
/// envio cabe no tempo de resposta mesmo em internet lenta.
const LADO_MAXIMO: u32 = 2560;
const BYTES_MAXIMO: usize = 1024 * 1024;

/// Imagem para a requisição à programação, em base64: do arquivo ou, com o caminho vazio, da área de
/// transferência. O erro é a mensagem que aparece para o técnico.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn imagem(caminho: &str) -> Result<String, String> {
    let original = if caminho.is_empty() {
        imagem_copiada()?
    } else {
        let falha = |err: &dyn std::fmt::Display| {
            log::warn!("Imagem não aberta: {err}");
            "Este arquivo não é uma imagem PNG, JPEG ou WebP.".to_owned()
        };
        let dados = std::fs::read(caminho).map_err(|e| falha(&e))?;
        image::load_from_memory(&dados).map_err(|e| falha(&e))?
    };
    preparar_imagem(original).map(crate::encode64)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn imagem_copiada() -> Result<image::DynamicImage, String> {
    const VAZIA: &str = "Não há imagem copiada. Use a tecla Print Screen ou copie uma imagem.";
    let mut area = arboard::Clipboard::new().map_err(|_| VAZIA.to_owned())?;
    let formatos = [
        arboard::ClipboardFormat::ImagePng,
        arboard::ClipboardFormat::ImageRgba,
    ];
    let mut lidos = area.get_formats(&formatos);
    // No Windows, outro programa pode estar com a área de transferência aberta.
    for _ in 0..5 {
        if !matches!(lidos, Err(arboard::Error::ClipboardOccupied)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        lidos = area.get_formats(&formatos);
    }
    let lidos = lidos.unwrap_or_else(|err| {
        log::warn!("Imagem copiada não lida: {err}");
        Vec::new()
    });
    lidos
        .into_iter()
        .find_map(|dado| match dado {
            arboard::ClipboardData::Image(arboard::ImageData::Png(p)) => {
                image::load_from_memory(&p).ok()
            }
            arboard::ClipboardData::Image(arboard::ImageData::Rgba(i)) => {
                image::RgbaImage::from_raw(i.width as _, i.height as _, i.bytes.into_owned())
                    .map(image::DynamicImage::ImageRgba8)
            }
            _ => None,
        })
        .ok_or_else(|| VAZIA.to_owned())
}

/// PNG, que mantém o texto nítido, ou JPEG quando o PNG fica grande.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn preparar_imagem(mut i: image::DynamicImage) -> Result<Vec<u8>, String> {
    if i.width().max(i.height()) > LADO_MAXIMO {
        i = i.resize(LADO_MAXIMO, LADO_MAXIMO, image::imageops::FilterType::Triangle);
    }
    let gravar = |i: &image::DynamicImage, formato: image::ImageOutputFormat| {
        let mut saida = std::io::Cursor::new(Vec::new());
        i.write_to(&mut saida, formato).map_err(|err| {
            log::error!("Imagem não convertida: {err}");
            "Não foi possível preparar a imagem.".to_owned()
        })?;
        Ok::<_, String>(saida.into_inner())
    };
    let png = gravar(&i, image::ImageOutputFormat::Png)?;
    if png.len() <= BYTES_MAXIMO {
        return Ok(png);
    }
    let i = image::DynamicImage::ImageRgb8(i.to_rgb8());
    let mut jpeg = Vec::new();
    for qualidade in [85, 60, 30] {
        jpeg = gravar(&i, image::ImageOutputFormat::Jpeg(qualidade))?;
        if jpeg.len() <= 2 * BYTES_MAXIMO {
            break;
        }
    }
    Ok(jpeg)
}

/// Argumento usado pelo MSI (`res/msi/CustomActions/Senha.cpp`) para entregar a senha.
pub const ARG_SENHA_DO_INSTALADOR: &str = "--senha-do-instalador";

/// Grava a senha permanente pedida na instalação e passa a aceitar conexões pela senha ou pelo
/// clique. O MSI chama como SYSTEM, antes de o serviço começar, com a senha na entrada padrão.
///
/// O erro traz o código de saída do processo, que o MSI escreve no registro da instalação.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn senha_do_instalador() -> Result<(), (i32, String)> {
    use std::io::Read;
    // Com outra conta, a senha iria para uma configuração que o serviço não lê.
    if !crate::platform::is_root() {
        return Err((2, "só o instalador pode usar este comando".to_owned()));
    }
    let arquivo = Config::file();
    if cfg!(windows) && !pasta_do_servico(&arquivo.to_string_lossy()) {
        return Err((
            3,
            format!("{} não é a configuração do serviço", arquivo.display()),
        ));
    }
    let mut senha = String::new();
    std::io::stdin()
        .take(1024)
        .read_to_string(&mut senha)
        .map_err(|err| (4, err.to_string()))?;
    gravar_senha(&senha).map_err(|err| (5, err.to_string()))
}

/// O serviço roda como SYSTEM, e a configuração dele fica no perfil LocalService.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn pasta_do_servico(arquivo: &str) -> bool {
    arquivo
        .to_lowercase()
        .contains("\\serviceprofiles\\localservice\\")
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn gravar_senha(senha: &str) -> ResultType<()> {
    if senha.is_empty() {
        bail!("senha vazia");
    }
    if !crate::trusted_devices::config::set_password(senha)? {
        bail!("senha recusada");
    }
    Config::set_option("approve-mode".to_owned(), "password-click".to_owned());
    // Sem a senha temporária, a tela inicial do cliente continua mostrando só o ID.
    Config::set_option(
        "verification-method".to_owned(),
        "use-permanent-password".to_owned(),
    );
    // Relê do disco: a gravação da configuração não devolve erro.
    crate::trusted_devices::config::snapshot()?;
    Ok(())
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
    let cfg = &*CONFIG;
    if cfg.servidor.is_empty() {
        return;
    }

    // Fixas: a pessoa não consegue trocar pela tela nem por linha de comando.
    if let Ok(mut map) = config::OVERWRITE_SETTINGS.write() {
        insert(
            &mut map,
            &[
                ("custom-rendezvous-server", &cfg.servidor),
                ("relay-server", &cfg.relay),
                ("api-server", &cfg.api),
                ("key", &cfg.chave_publica),
                // O atualizador original baixaria o RustDesk. O da Rapina é o rapina_atualizacao.rs.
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
    use hbb_common::{
        config::{Config, LocalConfig},
        password_security,
    };

    #[test]
    fn config_embutida_e_valida() {
        let cfg: RapinaConfig = serde_json::from_str(CONFIG_JSON).unwrap();
        assert!(!cfg.servidor.is_empty());
        assert!(cfg.api.starts_with("https://"));
        assert_eq!(versao().split('.').filter(|p| p.parse::<u16>().is_ok()).count(), 3);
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
    fn imagem_grande_e_reduzida() {
        let abrir = |i: image::DynamicImage| {
            let dados = preparar_imagem(i).unwrap();
            assert!(dados.len() < 5 * 1024 * 1024, "{}", dados.len());
            let tipo = image::guess_format(&dados).unwrap();
            (tipo, image::load_from_memory(&dados).unwrap())
        };
        let (tipo, i) = abrir(image::DynamicImage::new_rgba8(800, 600));
        assert_eq!((tipo, i.width()), (image::ImageFormat::Png, 800));
        // Ruído quase não comprime: é o pior caso.
        let mut n = 1u32;
        let ruido = image::RgbaImage::from_fn(3000, 3000, |_, _| {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            image::Rgba(n.to_le_bytes())
        });
        let (tipo, i) = abrir(ruido.into());
        assert_eq!((tipo, i.width(), i.height()), (image::ImageFormat::Jpeg, 2560, 2560));
        assert!(imagem("/nao/existe.png").is_err());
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
        assert!(pasta_do_servico(
            r"C:\Windows\ServiceProfiles\LocalService\AppData\Roaming\X\config\X.toml"
        ));
        assert!(!pasta_do_servico(
            r"C:\Users\Ana\AppData\Roaming\X\config\X.toml"
        ));
        // Senha da instalação: aceita pela senha permanente ou pelo clique.
        assert!(gravar_senha("").is_err());
        gravar_senha("Aç[1]{2} \"3\"").unwrap();
        assert!(Config::has_local_permanent_password());
        assert_eq!(Config::get_option("approve-mode"), "password-click");
        assert!(password_security::approve_mode() == password_security::ApproveMode::Both);
        assert!(password_security::has_valid_password());
        assert!(!password_security::temporary_enabled());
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
