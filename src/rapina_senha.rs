//! Senha Atual do cliente, levada ao banco de dados do sistema dele pelo RapinaUpdater.
//!
//! O sinal de vida avisa que há uma senha nova. O serviço busca a senha, grava um `.sql` ao lado de cada
//! `RapinaUpdater.exe` deste computador e executa o programa. O servidor só manda a senha: o comando SQL
//! é montado aqui, para que ele não consiga executar outra coisa no banco do cliente.

use hbb_common::{
    bail,
    chrono::{DateTime, Local},
    log, ResultType,
};
use serde_derive::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

const PROGRAMA: &str = "RapinaUpdater.exe";
/// Lista das pastas encontradas, na pasta de configuração do serviço.
const LISTA: &str = "rapina-updater-pastas.json";
const SENHA_MAXIMA: usize = 200;

/// O banco pode estar iniciando ou outra execução em andamento: vale insistir um pouco.
const TENTATIVAS: u32 = 3;

/// Resposta de `/api/senha/buscar`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Pedido {
    envio: i64,
    senha: String,
    /// Pedido pelo painel: procura as pastas de novo, sem usar a lista guardada.
    procurar: bool,
}

/// O que vai para o painel. Fica guardado até o servidor confirmar que recebeu, para a senha não ser
/// aplicada duas vezes.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Resultado {
    envio: i64,
    situacao: String,
    pastas: usize,
    aplicadas: usize,
    erro: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Lista {
    pastas: Vec<PathBuf>,
    procurado_em: String,
}

/// Como terminou uma execução do RapinaUpdater: código de saída, ou `None` se não terminou a tempo.
type Saida = Option<u32>;

fn script(senha: &str) -> ResultType<Vec<u8>> {
    if senha.is_empty()
        || senha.chars().count() > SENHA_MAXIMA
        || senha.chars().any(char::is_control)
    {
        bail!("A senha recebida não é válida");
    }
    // Apóstrofo dobrado, como o SQL pede. O RapinaUpdater lê UTF-8.
    let senha = senha.replace('\'', "''");
    Ok(format!("update empresa set contra = '{senha}';\r\nCommit Work;\r\n").into_bytes())
}

/// Nome ainda não usado em nenhuma das pastas.
fn nome_do_script(pastas: &[PathBuf], mut quando: DateTime<Local>) -> String {
    loop {
        let nome = format!("{}.sql", quando.format("%Y%m%d_%H%M%S"));
        if !pastas.iter().any(|p| p.join(&nome).exists()) {
            return nome;
        }
        quando = quando + hbb_common::chrono::Duration::seconds(1);
    }
}

fn gravar_novo(arquivo: &Path, conteudo: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(arquivo)?;
    f.write_all(conteudo)
}

/// Grava o script em `trabalho`, copia para todas as pastas, apaga o original e executa o programa de
/// cada uma.
fn aplicar(
    pedido: &Pedido,
    pastas: &[PathBuf],
    trabalho: &Path,
    executar: &dyn Fn(&Path) -> ResultType<Saida>,
    espera: Duration,
) -> Resultado {
    let mut r = Resultado {
        envio: pedido.envio,
        situacao: "FALHOU".to_owned(),
        pastas: pastas.len(),
        ..Default::default()
    };
    if pastas.is_empty() {
        r.situacao = "SEM_PASTA".to_owned();
        return r;
    }
    let mut erros = Vec::new();
    let nome = nome_do_script(pastas, Local::now());
    let original = trabalho.join(&nome);
    let gravado = script(&pedido.senha).and_then(|conteudo| {
        fs::remove_file(&original).ok();
        Ok(gravar_novo(&original, &conteudo)?)
    });
    if let Err(err) = gravado {
        fs::remove_file(&original).ok();
        r.erro = format!("O arquivo .sql não foi gravado: {err}");
        return r;
    }
    let mut copiadas = Vec::new();
    for pasta in pastas {
        // Lê e grava em vez de copiar, para o arquivo ficar com as permissões da pasta de destino.
        let destino = pasta.join(&nome);
        match fs::read(&original).and_then(|c| gravar_novo(&destino, &c)) {
            Ok(()) => copiadas.push(pasta),
            Err(err) => erros.push(format!(
                "{}: não foi possível copiar ({err})",
                pasta.display()
            )),
        }
    }
    if let Err(err) = fs::remove_file(&original) {
        log::error!("Senha: o arquivo original não foi apagado: {err}");
    }
    for pasta in copiadas {
        match executar_ate_aplicar(pasta, &nome, executar, espera) {
            Ok(()) => r.aplicadas += 1,
            Err(err) => erros.push(format!("{}: {err}", pasta.display())),
        }
    }
    if erros.is_empty() {
        r.situacao = "APLICADA".to_owned();
    }
    r.erro = erros.join("; ").chars().take(500).collect();
    r
}

/// O RapinaUpdater move o arquivo para `RapinaUpdater\OK` ou `RapinaUpdater\Error`. Enquanto ele continua
/// na pasta, o programa não chegou a rodar o script.
fn executar_ate_aplicar(
    pasta: &Path,
    nome: &str,
    executar: &dyn Fn(&Path) -> ResultType<Saida>,
    espera: Duration,
) -> ResultType<()> {
    let mut saida = None;
    for vez in 0..TENTATIVAS {
        if vez > 0 {
            std::thread::sleep(espera);
        }
        saida = executar(&pasta.join(PROGRAMA))?;
        if pasta.join(PROGRAMA_PASTA).join("OK").join(nome).exists() {
            return Ok(());
        }
        if pasta.join(PROGRAMA_PASTA).join("Error").join(nome).exists() {
            bail!("o banco recusou o comando, veja o RapinaUpdater.log");
        }
        if saida.is_none() {
            bail!("o RapinaUpdater não terminou a tempo");
        }
        if !pasta.join(nome).exists() {
            break;
        }
    }
    match saida {
        Some(0) if !pasta.join(nome).exists() => Ok(()),
        Some(codigo) => bail!(
            "o RapinaUpdater não executou o arquivo (código {codigo}), confira o banco, o Config.txt e o RapinaUpdater.log"
        ),
        None => bail!("o RapinaUpdater não terminou a tempo"),
    }
}

/// Pasta que o RapinaUpdater cria ao lado do programa.
const PROGRAMA_PASTA: &str = "RapinaUpdater";

/// Usa a lista guardada. Procura de novo se ela não existe, está vazia ou aponta para uma pasta que não
/// tem mais o programa.
fn pastas(lista: &Path, procurar: bool, raizes: &dyn Fn() -> Vec<PathBuf>) -> Vec<PathBuf> {
    if !procurar {
        let guardada: Lista = fs::read(lista)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if !guardada.pastas.is_empty() && guardada.pastas.iter().all(|p| p.join(PROGRAMA).is_file())
        {
            return guardada.pastas;
        }
    }
    log::info!("Senha: procurando o {PROGRAMA}");
    let achadas = procurar_programa(raizes());
    #[cfg(target_os = "windows")]
    windows::fim_da_busca();
    log::info!("Senha: {PROGRAMA} em {} pasta(s)", achadas.len());
    let nova = Lista {
        pastas: achadas,
        procurado_em: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };
    let gravada = serde_json::to_vec_pretty(&nova)
        .map_err(std::io::Error::from)
        .and_then(|b| fs::write(lista, b));
    if let Err(err) = gravada {
        log::error!("Senha: a lista de pastas não foi gravada: {err}");
    }
    nova.pastas
}

/// Não entra em atalhos de pasta, que repetiriam pastas ou nunca acabariam.
fn procurar_programa(raizes: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut achadas = Vec::new();
    let mut fila = raizes;
    while let Some(pasta) = fila.pop() {
        // Pasta sem permissão ou apagada no meio da busca: segue com as outras.
        let Ok(itens) = fs::read_dir(&pasta) else {
            continue;
        };
        for item in itens.flatten() {
            let Ok(tipo) = item.file_type() else {
                continue;
            };
            let nome = item.file_name().to_string_lossy().to_lowercase();
            if tipo.is_dir() {
                if !ignorada(&nome, pasta.parent().is_none()) && !atalho(&item) {
                    fila.push(item.path());
                }
            } else if tipo.is_file() && nome == PROGRAMA.to_lowercase() {
                achadas.push(pasta.clone());
            }
        }
    }
    achadas.sort();
    achadas
}

fn ignorada(nome: &str, na_raiz: bool) -> bool {
    na_raiz && ["windows", "$recycle.bin", "system volume information"].contains(&nome)
}

#[cfg(windows)]
fn atalho(item: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    // A pasta do OneDrive também é um reparse point, mas não um atalho.
    match item.metadata() {
        Ok(m) => {
            m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                && (m.file_type().is_symlink() || fs::read_link(item.path()).is_ok())
                || m.file_attributes() & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS != 0
        }
        Err(_) => true,
    }
}

#[cfg(not(windows))]
fn atalho(_item: &fs::DirEntry) -> bool {
    false
}

#[cfg(target_os = "windows")]
pub use self::windows::avisar;

#[cfg(target_os = "windows")]
mod windows {
    use super::*;
    use hbb_common::{
        config::{Config, Status},
        tokio,
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use winapi::um::{
        fileapi::{GetDriveTypeW, GetLogicalDrives},
        processthreadsapi::{GetCurrentThread, SetThreadPriority},
        winbase::{DRIVE_FIXED, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END},
    };

    const STATUS_RESULTADO: &str = "rapina-senha-resultado";
    const TEMPO_MAXIMO: Duration = Duration::from_secs(5 * 60);
    const ESPERA: Duration = Duration::from_secs(60);

    static OCUPADO: AtomicBool = AtomicBool::new(false);

    /// Chamado a cada sinal de vida enquanto houver senha para aplicar. Não segura quem chama.
    pub fn avisar(envio: i64) {
        if !crate::is_server() || !crate::platform::is_root() || !crate::platform::is_installed() {
            return;
        }
        if OCUPADO.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            if let Err(err) = cuidar(envio) {
                log::error!("Senha: {err}");
            }
            OCUPADO.store(false, Ordering::SeqCst);
        });
    }

    fn cuidar(envio: i64) -> ResultType<()> {
        let guardado: Resultado =
            serde_json::from_str(&Status::get(STATUS_RESULTADO)).unwrap_or_default();
        if guardado.envio == envio && envio != 0 {
            // Já aplicada: só o servidor não ficou sabendo.
            return devolver(&guardado);
        }
        // O programa roda como a pessoa que está no Windows. Sem ninguém, espera o próximo aviso.
        if crate::platform::sessao_com_usuario().is_none() {
            return Ok(());
        }
        let Some(pedido) = buscar()? else {
            return Ok(());
        };
        let lista = Config::path(LISTA);
        let trabalho = lista.parent().map(Path::to_path_buf).unwrap_or_default();
        fs::create_dir_all(&trabalho)?;
        let onde = pastas(&lista, pedido.procurar, &discos);
        let r = aplicar(&pedido, &onde, &trabalho, &executar, ESPERA);
        log::info!(
            "Senha: {} em {} de {} pasta(s) {}",
            r.situacao,
            r.aplicadas,
            r.pastas,
            r.erro
        );
        Status::set(STATUS_RESULTADO, serde_json::to_string(&r)?);
        devolver(&r)
    }

    /// Nunca com os poderes do serviço: o programa fica numa pasta em que qualquer um pode gravar, e quem
    /// o trocasse ganharia o computador inteiro.
    fn executar(programa: &Path) -> ResultType<Saida> {
        let Some(sessao) = crate::platform::sessao_com_usuario() else {
            bail!("ninguém está usando o Windows");
        };
        crate::platform::executar_como_usuario(programa, sessao, TEMPO_MAXIMO)
    }

    /// Só os discos do próprio computador: um programa em pasta de rede é achado no servidor dela.
    pub(super) fn discos() -> Vec<PathBuf> {
        unsafe {
            // A busca lê o disco inteiro e não pode atrapalhar quem está trabalhando.
            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN as _);
            let letras = GetLogicalDrives();
            (0..26u8)
                .filter(|i| letras & (1 << i) != 0)
                .map(|i| format!("{}:\\", (b'A' + i) as char))
                .filter(|d| {
                    let nome: Vec<u16> = d.encode_utf16().chain(Some(0)).collect();
                    GetDriveTypeW(nome.as_ptr()) == DRIVE_FIXED
                })
                .map(PathBuf::from)
                .collect()
        }
    }

    fn corpo() -> serde_json::Value {
        json!({
            "id": Config::get_id(),
            "uuid": crate::encode64(hbb_common::get_uuid()),
        })
    }

    #[tokio::main(flavor = "current_thread")]
    async fn buscar() -> ResultType<Option<Pedido>> {
        let (status, resposta) = crate::post_request_with_status(
            format!("{}/api/senha/buscar", crate::rapina::api()),
            corpo().to_string(),
            "",
        )
        .await?;
        match status {
            // O erro não leva a resposta junto, que tem a senha.
            200 => match serde_json::from_str(&resposta) {
                Ok(pedido) => Ok(Some(pedido)),
                Err(_) => bail!("resposta inesperada do servidor"),
            },
            204 => Ok(None),
            _ => bail!("resposta {status} do servidor"),
        }
    }

    #[tokio::main(flavor = "current_thread")]
    async fn devolver(r: &Resultado) -> ResultType<()> {
        let mut v = corpo();
        v["envio"] = json!(r.envio);
        v["situacao"] = json!(r.situacao);
        v["pastas"] = json!(r.pastas);
        v["aplicadas"] = json!(r.aplicadas);
        v["erro"] = json!(r.erro);
        let (status, _) = crate::post_request_with_status(
            format!("{}/api/senha/resultado", crate::rapina::api()),
            v.to_string(),
            "",
        )
        .await?;
        if status != 200 {
            bail!("resposta {status} do servidor ao resultado");
        }
        Ok(())
    }

    /// Volta ao normal quando a busca termina.
    pub(super) fn fim_da_busca() {
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END as _);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Pasta(PathBuf);

    impl Pasta {
        fn nova() -> Self {
            let p = std::env::temp_dir()
                .join(format!("rapina-senha-{}", hbb_common::uuid::Uuid::new_v4()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }

        fn programa(&self, caminho: &str) -> PathBuf {
            let p = self.0.join(caminho);
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join(PROGRAMA), "").unwrap();
            p
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn sqls(p: &Path) -> Vec<PathBuf> {
        let mut v: Vec<_> = fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|i| i.path())
            .filter(|p| p.extension().map_or(false, |e| e == "sql"))
            .collect();
        v.sort();
        v
    }

    /// Faz o que o RapinaUpdater faz com o arquivo.
    fn mover(programa: &Path, para: &str) {
        let pasta = programa.parent().unwrap();
        let destino = pasta.join(PROGRAMA_PASTA).join(para);
        fs::create_dir_all(&destino).unwrap();
        for a in sqls(pasta) {
            fs::rename(&a, destino.join(a.file_name().unwrap())).unwrap();
        }
    }

    fn pedido(senha: &str) -> Pedido {
        Pedido {
            envio: 7,
            senha: senha.to_owned(),
            procurar: false,
        }
    }

    #[test]
    fn monta_o_script() {
        assert_eq!(
            script("AB12").unwrap(),
            b"update empresa set contra = 'AB12';\r\nCommit Work;\r\n"
        );
        assert_eq!(
            script("a'; delete from x; --").unwrap(),
            b"update empresa set contra = 'a''; delete from x; --';\r\nCommit Work;\r\n"
        );
        for ruim in ["", "a\nb", "a\0b", &"x".repeat(201)] {
            assert!(script(ruim).is_err());
        }
    }

    #[test]
    fn nome_com_data_e_hora_sem_repetir() {
        let t = Pasta::nova();
        let quando = "2026-12-29T09:05:59"
            .parse::<hbb_common::chrono::NaiveDateTime>()
            .unwrap();
        let quando = quando.and_local_timezone(Local).unwrap();
        let onde = [t.0.clone()];
        assert_eq!(nome_do_script(&onde, quando), "20261229_090559.sql");
        fs::write(t.0.join("20261229_090559.sql"), "").unwrap();
        assert_eq!(nome_do_script(&onde, quando), "20261229_090600.sql");
    }

    #[test]
    fn copia_para_todas_apaga_o_original_e_executa() {
        let t = Pasta::nova();
        let onde = vec![t.programa("a"), t.programa("b")];
        let executados = RefCell::new(Vec::new());
        let r = aplicar(
            &pedido("X1"),
            &onde,
            &t.0,
            &|exe| {
                // Já copiado para todas e com o original apagado antes da primeira execução.
                if executados.borrow().is_empty() {
                    assert!(onde.iter().all(|p| sqls(p).len() == 1));
                    assert!(sqls(&t.0).is_empty());
                    assert_eq!(fs::read(&sqls(&onde[1])[0]).unwrap(), script("X1").unwrap());
                }
                executados.borrow_mut().push(exe.to_path_buf());
                mover(exe, "OK");
                Ok(Some(0))
            },
            Duration::ZERO,
        );
        assert_eq!(
            (r.envio, r.situacao.as_str(), r.pastas, r.aplicadas),
            (7, "APLICADA", 2, 2)
        );
        assert_eq!(
            executados.into_inner(),
            vec![onde[0].join(PROGRAMA), onde[1].join(PROGRAMA)]
        );
        assert!(!serde_json::to_string(&r).unwrap().contains("X1"));
    }

    #[test]
    fn conta_as_falhas_de_cada_pasta() {
        let t = Pasta::nova();
        let onde = vec![
            t.programa("a"),
            t.programa("b"),
            t.programa("c"),
            t.0.join("sumiu"),
        ];
        let vezes = RefCell::new(0);
        let r = aplicar(
            &pedido("X"),
            &onde,
            &t.0,
            &|exe| {
                if exe.starts_with(&onde[0]) {
                    mover(exe, "Error");
                    return Ok(Some(1));
                }
                if exe.starts_with(&onde[1]) {
                    *vezes.borrow_mut() += 1;
                    return Ok(Some(2));
                }
                mover(exe, "OK");
                Ok(Some(0))
            },
            Duration::ZERO,
        );
        assert_eq!(
            (r.situacao.as_str(), r.pastas, r.aplicadas),
            ("FALHOU", 4, 1)
        );
        assert!(
            r.erro.contains("recusou") && r.erro.contains("código 2") && r.erro.contains("copiar"),
            "{}",
            r.erro
        );
        assert_eq!(vezes.into_inner(), TENTATIVAS);

        assert_eq!(
            aplicar(&pedido("X"), &[], &t.0, &|_| Ok(None), Duration::ZERO).situacao,
            "SEM_PASTA"
        );
        let r = aplicar(
            &pedido("a\nb"),
            &onde[..1],
            &t.0,
            &|_| panic!(),
            Duration::ZERO,
        );
        assert_eq!(r.situacao, "FALHOU");
        assert!(sqls(&t.0).is_empty());
    }

    #[test]
    fn guarda_as_pastas_e_so_procura_de_novo_quando_precisa() {
        let t = Pasta::nova();
        let lista = t.0.join(LISTA);
        let (a, b) = (t.programa("Softcor/RapinaUpdater"), t.programa("windows/x"));
        let buscas = RefCell::new(0);
        let raizes = || {
            *buscas.borrow_mut() += 1;
            vec![t.0.clone()]
        };
        assert_eq!(pastas(&lista, false, &raizes), vec![a.clone(), b.clone()]);
        let c = t.programa("nova");
        assert_eq!(pastas(&lista, false, &raizes), vec![a.clone(), b.clone()]);
        assert_eq!(*buscas.borrow(), 1);
        // Pedido pelo painel, programa que mudou de pasta e lista estragada.
        assert_eq!(
            pastas(&lista, true, &raizes),
            vec![a.clone(), c.clone(), b.clone()]
        );
        fs::remove_file(b.join(PROGRAMA)).unwrap();
        assert_eq!(pastas(&lista, false, &raizes), vec![a.clone(), c.clone()]);
        fs::write(&lista, "{").unwrap();
        assert_eq!(pastas(&lista, false, &raizes), vec![a, c]);
        assert_eq!(*buscas.borrow(), 4);
    }

    #[test]
    fn nao_entra_nas_pastas_do_sistema() {
        assert!(ignorada("windows", true));
        assert!(!ignorada("windows", false));
        assert!(ignorada("$recycle.bin", true));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn acha_os_discos_do_computador() {
        let discos = windows::discos();
        windows::fim_da_busca();
        assert!(discos.contains(&PathBuf::from("C:\\")), "{discos:?}");
    }
}
