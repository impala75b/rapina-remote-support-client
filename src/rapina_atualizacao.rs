//! Atualização automática do Rapina Remote Support.
//!
//! O processo do serviço (`--server`) pergunta ao servidor da Rapina se há versão liberada para este
//! computador, baixa o MSI e instala sem mostrar janela. Só vale o que foi assinado com a chave da
//! Rapina: o servidor distribui o pacote, mas não consegue trocar o conteúdo dele.

use hbb_common::{
    bail,
    config::{Config, Status},
    log,
    sodiumoxide::crypto::sign,
    ResultType,
};
use serde_derive::{Deserialize, Serialize};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        mpsc::{channel, Receiver, Sender},
        Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Nome usado na conversa entre a tela e o serviço: sem valor devolve a situação, com valor manda
/// procurar agora.
pub const NOME_IPC: &str = "rapina-atualizacao";

const PRODUTO: &str = "RapinaRemoteSupport";
const PLATAFORMA: &str = "windows-x64";
const TAMANHO_MAXIMO: u64 = 300 * 1024 * 1024;

const PRIMEIRA_CONSULTA: Duration = Duration::from_secs(60);
const INTERVALO: Duration = Duration::from_secs(60 * 60);
/// Com a versão já baixada, esperando o atendimento terminar ou a pessoa sair do aplicativo.
const INTERVALO_ESPERA: Duration = Duration::from_secs(5 * 60);

const STATUS_TENTATIVA: &str = "rapina-atualizacao-tentativa";

/// Resposta de `/api/atualizacao/verificar`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Oferta {
    /// Texto exato que foi assinado.
    manifesto: String,
    assinatura: String,
    caminho: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Manifesto {
    produto: String,
    versao: String,
    plataforma: String,
    tamanho: u64,
    sha256: String,
}

/// O que a tela "Sobre" mostra.
#[derive(Clone, Debug, Default, Serialize)]
struct Situacao {
    /// procurando, atual, baixando, aguardando, instalando ou falhou.
    fase: &'static str,
    versao: String,
    mensagem: String,
}

/// Guardada antes de instalar. Se o serviço voltar ainda na versão velha, a instalação falhou.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Tentativa {
    versao: String,
    vezes: u32,
    quando: u64,
    erro: String,
}

lazy_static::lazy_static! {
    static ref SITUACAO: Mutex<Situacao> = Default::default();
    static ref PEDIDOS: Mutex<Option<Sender<()>>> = Default::default();
}

/// Começa a procurar versões. Chamado uma vez, pelo serviço do aplicativo instalado.
pub fn iniciar() {
    let mut pedidos = PEDIDOS.lock().unwrap();
    if pedidos.is_some() {
        return;
    }
    let (tx, rx) = channel();
    *pedidos = Some(tx);
    std::thread::spawn(move || rodar(rx));
}

/// Situação em JSON. Vazia quando este processo não cuida da atualização.
pub fn situacao() -> String {
    if PEDIDOS.lock().unwrap().is_none() {
        return String::new();
    }
    serde_json::to_string(&*SITUACAO.lock().unwrap()).unwrap_or_default()
}

/// Pedido da pessoa pela tela: não espera a próxima consulta nem o computador ficar parado.
pub fn procurar_agora() {
    if let Some(tx) = PEDIDOS.lock().unwrap().as_ref() {
        mudar("procurando", "", "");
        tx.send(()).ok();
    }
}

fn mudar(fase: &'static str, versao: &str, mensagem: &str) {
    *SITUACAO.lock().unwrap() = Situacao {
        fase,
        versao: versao.to_owned(),
        mensagem: mensagem.to_owned(),
    };
}

fn rodar(pedidos: Receiver<()>) {
    #[cfg(target_os = "windows")]
    windows::reabrir_janelas();
    let mut espera = PRIMEIRA_CONSULTA;
    loop {
        let pela_tela = pedidos.recv_timeout(espera).is_ok();
        // Cliques repetidos valem um só.
        while pedidos.try_recv().is_ok() {}
        espera = match procurar(pela_tela) {
            Ok(espera) => espera,
            Err(err) => {
                log::error!("Atualização: {err}");
                mudar(
                    "falhou",
                    "",
                    "Não foi possível falar com o servidor da Rapina. O aplicativo tenta de novo sozinho.",
                );
                INTERVALO
            }
        };
        // Muitos computadores ligam no mesmo horário: espalha as consultas.
        espera += Duration::from_secs(hbb_common::rand::random::<u64>() % (espera.as_secs() / 10));
    }
}

/// Uma consulta completa. Devolve quanto esperar até a próxima.
fn procurar(pela_tela: bool) -> ResultType<Duration> {
    let mut tentativa: Tentativa = ler_status(STATUS_TENTATIVA);
    if !tentativa.versao.is_empty() && !mais_nova(&tentativa.versao, crate::rapina::versao()) {
        log::info!("Atualizado para a versão {}", crate::rapina::versao());
        Status::set(STATUS_TENTATIVA, String::new());
        tentativa = Default::default();
    }
    let api = crate::rapina::api();
    let Some(oferta) = consultar(&api, &tentativa)? else {
        mudar("atual", crate::rapina::versao(), "");
        return Ok(INTERVALO);
    };
    let novo = match conferir(
        &oferta,
        crate::rapina::chave_atualizacao(),
        crate::rapina::versao(),
    ) {
        Ok(novo) => novo,
        Err(err) => {
            log::error!("Atualização recusada: {err}");
            mudar(
                "falhou",
                "",
                "O pacote enviado pelo servidor não foi aceito. Avise a Rapina.",
            );
            return Ok(INTERVALO);
        }
    };
    if tentativa.versao == novo.versao && !pela_tela && !pode_repetir(&tentativa, agora()) {
        mudar(
            "falhou",
            &novo.versao,
            "A instalação não terminou. O aplicativo tenta de novo sozinho.",
        );
        return Ok(INTERVALO);
    }

    mudar("baixando", &novo.versao, "");
    let arquivo = match baixar(&api, &oferta.caminho, &novo) {
        Ok(arquivo) => arquivo,
        // O servidor limita os downloads ao mesmo tempo. Não vale esperar uma hora por isso.
        Err(err) => {
            log::warn!("Download da versão {}: {err}", novo.versao);
            mudar(
                "falhou",
                &novo.versao,
                "O download não terminou. O aplicativo tenta de novo em alguns minutos.",
            );
            return Ok(INTERVALO_ESPERA);
        }
    };
    if let Some(motivo) = motivo_para_esperar(pela_tela) {
        mudar("aguardando", &novo.versao, motivo);
        return Ok(INTERVALO_ESPERA);
    }

    mudar("instalando", &novo.versao, "");
    let vezes = if tentativa.versao == novo.versao {
        tentativa.vezes
    } else {
        0
    };
    let mut tentativa = Tentativa {
        versao: novo.versao.clone(),
        vezes: vezes + 1,
        quando: agora(),
        erro: "A instalação foi interrompida".to_owned(),
    };
    gravar_status(STATUS_TENTATIVA, &tentativa);
    log::info!("Instalando a versão {}", novo.versao);
    // Dando certo, o instalador encerra este processo no meio da chamada.
    if let Err(err) = instalar(&arquivo, &novo.sha256) {
        log::error!("Instalação da versão {}: {err}", novo.versao);
        tentativa.erro = err.to_string().chars().take(300).collect();
        gravar_status(STATUS_TENTATIVA, &tentativa);
        crate::updater::remove_update_file(&arquivo);
        mudar(
            "falhou",
            &novo.versao,
            "A instalação não terminou. O aplicativo tenta de novo sozinho.",
        );
    }
    Ok(INTERVALO)
}

#[hbb_common::tokio::main(flavor = "current_thread")]
async fn consultar(api: &str, tentativa: &Tentativa) -> ResultType<Option<Oferta>> {
    let mut corpo = json!({
        "id": Config::get_id(),
        "uuid": crate::encode64(hbb_common::get_uuid()),
        "versao": crate::rapina::versao(),
    });
    if !tentativa.versao.is_empty() {
        corpo["falhou"] = json!(tentativa.versao);
        corpo["erro"] = json!(tentativa.erro);
    }
    let (status, resposta) = crate::post_request_with_status(
        format!("{api}/api/atualizacao/verificar"),
        corpo.to_string(),
        "",
    )
    .await?;
    match status {
        200 => Ok(Some(serde_json::from_str(&resposta)?)),
        204 => Ok(None),
        _ => bail!("resposta {status} do servidor"),
    }
}

/// Só passa o que a Rapina assinou, para este produto, e mais novo que o instalado. A comparação de
/// versão impede que um servidor invadido volte os computadores para uma versão antiga e com falha.
fn conferir(oferta: &Oferta, chave: &str, atual: &str) -> ResultType<Manifesto> {
    let chave = crate::decode64(chave)
        .ok()
        .and_then(|b| sign::PublicKey::from_slice(&b));
    let Some(chave) = chave else {
        bail!("este aplicativo foi gerado sem a chave de atualização");
    };
    let assinatura = crate::decode64(oferta.assinatura.trim())
        .ok()
        .and_then(|b| sign::Signature::from_bytes(&b).ok());
    let valida = assinatura
        .map(|a| sign::verify_detached(&a, oferta.manifesto.as_bytes(), &chave))
        .unwrap_or(false);
    if !valida {
        bail!("assinatura do pacote não confere");
    }
    let m: Manifesto = serde_json::from_str(&oferta.manifesto)?;
    if m.produto != PRODUTO || m.plataforma != PLATAFORMA {
        bail!("pacote de outro produto: {} {}", m.produto, m.plataforma);
    }
    if !mais_nova(&m.versao, atual) {
        bail!("versão {} não é mais nova que a {atual}", m.versao);
    }
    if m.tamanho == 0 || m.tamanho > TAMANHO_MAXIMO {
        bail!("tamanho inesperado: {}", m.tamanho);
    }
    if !oferta.caminho.starts_with("/api/atualizacao/arquivo/") {
        bail!("endereço inesperado: {}", oferta.caminho);
    }
    Ok(m)
}

fn numeros(versao: &str) -> Option<[u32; 3]> {
    let partes = versao
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<Vec<u32>>>()?;
    partes.try_into().ok()
}

fn mais_nova(versao: &str, que: &str) -> bool {
    match (numeros(versao), numeros(que)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Um pacote com problema não pode ficar reinstalando de hora em hora.
fn pode_repetir(t: &Tentativa, agora: u64) -> bool {
    let horas = match t.vezes {
        0 | 1 => 1,
        2 => 6,
        _ => 24,
    };
    // Relógio atrasado depois da tentativa: melhor tentar que esperar para sempre.
    agora < t.quando || agora - t.quando >= horas * 3600
}

fn baixar(api: &str, caminho: &str, novo: &Manifesto) -> ResultType<PathBuf> {
    // O nome não vem do servidor; a versão já foi conferida e só tem números e pontos.
    let arquivo = std::env::temp_dir().join(format!("{PRODUTO}-{}.msi", novo.versao));
    crate::updater::ensure_verified_update_artifact(
        &format!("{api}{caminho}"),
        &arquivo,
        novo.tamanho,
        &novo.sha256,
    )?;
    Ok(arquivo)
}

fn motivo_para_esperar(pela_tela: bool) -> Option<&'static str> {
    if !crate::updater::has_no_active_conns() {
        return Some("A atualização começa quando o atendimento terminar.");
    }
    #[cfg(target_os = "windows")]
    if !pela_tela && windows::em_uso() {
        return Some(
            "A atualização começa quando o aplicativo for fechado ou o computador ficar parado.",
        );
    }
    let _ = pela_tela;
    None
}

#[cfg(target_os = "windows")]
fn instalar(arquivo: &std::path::Path, sha256: &str) -> ResultType<()> {
    windows::guardar_janelas();
    let r = crate::platform::update_me_msi(&arquivo.to_string_lossy(), sha256, true);
    if r.is_err() {
        // Falhou com este processo vivo: devolve o que o instalador tiver fechado.
        windows::reabrir_janelas();
    }
    r
}

#[cfg(not(target_os = "windows"))]
fn instalar(_arquivo: &std::path::Path, _sha256: &str) -> ResultType<()> {
    bail!("instalação automática só no Windows")
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn ler_status<T: Default + serde::de::DeserializeOwned>(nome: &str) -> T {
    serde_json::from_str(&Status::get(nome)).unwrap_or_default()
}

fn gravar_status<T: serde::Serialize>(nome: &str, valor: &T) {
    Status::set(nome, serde_json::to_string(valor).unwrap_or_default());
}

#[cfg(target_os = "windows")]
mod windows {
    use super::*;
    use crate::platform::{
        get_pids_of_process_with_args, get_session_id_of_process, run_exe_in_session,
    };
    use hbb_common::allow_err;
    use winapi::um::{
        sysinfoapi::GetTickCount,
        winuser::{GetLastInputInfo, LASTINPUTINFO},
    };

    /// Tempo sem mouse nem teclado para fechar a janela do aplicativo e atualizar.
    const OCIOSO: Duration = Duration::from_secs(10 * 60);

    const STATUS_JANELAS: &str = "rapina-atualizacao-janelas";
    /// As janelas voltam só se a atualização acabou de acontecer.
    const VALIDADE: u64 = 60 * 60;

    /// Sessões do Windows com o aplicativo aberto, para abrir de novo depois de atualizar.
    #[derive(Debug, Default, Deserialize, Serialize)]
    #[serde(default)]
    struct Janelas {
        quando: u64,
        bandeja: Vec<u32>,
        principal: Vec<u32>,
    }

    fn sessoes(args: &[&str]) -> Vec<u32> {
        let exe = format!("{}.exe", crate::get_app_name());
        let mut s: Vec<u32> = get_pids_of_process_with_args(&exe, args)
            .iter()
            .filter_map(|pid| get_session_id_of_process(pid.as_u32()))
            .filter(|s| *s != 0)
            .collect();
        s.sort_unstable();
        s.dedup();
        s
    }

    /// Há janela aberta do aplicativo e alguém mexendo no computador.
    pub fn em_uso() -> bool {
        !sessoes(&[]).is_empty() && parado_ha() < OCIOSO
    }

    fn parado_ha() -> Duration {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // O serviço roda na sessão da pessoa, então a informação é a dela.
        let ms = unsafe {
            if GetLastInputInfo(&mut info) == 0 {
                return Duration::ZERO;
            }
            GetTickCount().wrapping_sub(info.dwTime)
        };
        Duration::from_millis(ms as u64)
    }

    pub fn guardar_janelas() {
        gravar_status(
            STATUS_JANELAS,
            &Janelas {
                quando: agora(),
                bandeja: sessoes(&["--tray"]),
                principal: sessoes(&[]),
            },
        );
    }

    /// O instalador roda como SYSTEM e não abre janela na sessão de ninguém. Quem abre é o serviço,
    /// já na versão nova.
    pub fn reabrir_janelas() {
        let j: Janelas = ler_status(STATUS_JANELAS);
        if j.quando == 0 {
            return;
        }
        Status::set(STATUS_JANELAS, String::new());
        if agora().saturating_sub(j.quando) > VALIDADE {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let exe = exe.to_string_lossy();
        for (args, antes) in [(vec!["--tray"], j.bandeja), (vec![], j.principal)] {
            let abertas = sessoes(&args);
            for s in antes.into_iter().filter(|s| !abertas.contains(s)) {
                allow_err!(run_exe_in_session(&exe, args.clone(), s, true));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oferta(chave: &sign::SecretKey, versao: &str, produto: &str) -> Oferta {
        let manifesto = json!({
            "produto": produto, "versao": versao, "plataforma": PLATAFORMA,
            "arquivo": "x.msi", "tamanho": 10, "sha256": "00",
        })
        .to_string();
        let assinatura = sign::sign_detached(manifesto.as_bytes(), chave);
        Oferta {
            manifesto,
            assinatura: crate::encode64(assinatura.to_bytes()),
            caminho: "/api/atualizacao/arquivo/00".to_owned(),
        }
    }

    #[test]
    fn so_aceita_pacote_assinado_e_mais_novo() {
        let (publica, secreta) = sign::gen_keypair();
        let chave = crate::encode64(publica.0);
        let boa = oferta(&secreta, "0.9.1", PRODUTO);
        assert_eq!(conferir(&boa, &chave, "0.9.0").unwrap().versao, "0.9.1");

        let erro = |o: &Oferta, chave: &str, atual: &str| {
            conferir(o, chave, atual).unwrap_err().to_string()
        };
        assert!(erro(&boa, &chave, "0.9.1").contains("não é mais nova"));
        assert!(erro(&boa, &chave, "1.0.0").contains("não é mais nova"));
        assert!(erro(&boa, "", "0.9.0").contains("sem a chave"));
        let outra = crate::encode64(sign::gen_keypair().0 .0);
        assert!(erro(&boa, &outra, "0.9.0").contains("assinatura"));

        let mut trocada = oferta(&secreta, "0.9.1", PRODUTO);
        trocada.manifesto = trocada.manifesto.replace("0.9.1", "0.9.2");
        assert!(erro(&trocada, &chave, "0.9.0").contains("assinatura"));
        let mut sem = oferta(&secreta, "0.9.1", PRODUTO);
        sem.assinatura.clear();
        assert!(erro(&sem, &chave, "0.9.0").contains("assinatura"));
        let mut fora = oferta(&secreta, "0.9.1", PRODUTO);
        fora.caminho = "@outro.exemplo/x".to_owned();
        assert!(erro(&fora, &chave, "0.9.0").contains("endereço"));
        assert!(erro(&oferta(&secreta, "0.9.1", "Outro"), &chave, "0.9.0").contains("produto"));
    }

    #[test]
    fn compara_versoes_por_numero() {
        assert!(mais_nova("0.10.0", "0.9.9"));
        assert!(mais_nova("1.0.0", "0.99.99"));
        assert!(!mais_nova("0.9.0", "0.9.0"));
        for torta in ["", "1", "1.0", "1.0.0.0", "1.0.x", "../1.0.0"] {
            assert!(!mais_nova(torta, "0.9.0"), "{torta}");
        }
    }

    #[test]
    fn repete_cada_vez_mais_espacado() {
        let t = |vezes| Tentativa {
            vezes,
            quando: 1_000_000,
            ..Default::default()
        };
        for (vezes, horas) in [(1, 1), (2, 6), (3, 24), (9, 24)] {
            assert!(!pode_repetir(&t(vezes), 1_000_000 + horas * 3600 - 1));
            assert!(pode_repetir(&t(vezes), 1_000_000 + horas * 3600));
        }
        assert!(pode_repetir(&t(3), 10));
    }
}
