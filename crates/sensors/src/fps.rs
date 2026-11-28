//! FPS do jogo em execução, lido dos logs do MangoHud.
//!
//! O sistema não sabe o FPS de um jogo: só quem desenha os quadros sabe. O
//! MangoHud (camada Vulkan/OpenGL) mede e, com `output_folder` + `autostart_log`,
//! grava um CSV durante a partida. Com `log_interval=0` é uma linha por quadro, com o
//! frame time daquele quadro: dá para ver engasgos, não só a média. Aqui lemos, a cada
//! chamada, só as linhas novas do CSV mais recente. Os logs vão para
//! `~/.cache/open-turzx/mangohud` (~50 MB por hora de jogo) e são apagados logo
//! depois que o jogo fecha.
//!
//! Observação: com `no_display` o MangoHud não grava o log. Por isso o modo
//! automático deixa o overlay "visível" porém transparente (`alpha=0`).
//!
//! Modo automático: além do bloco no MangoHud.conf, `MANGOHUD=1` vai para o
//! `environment.d` da sessão, o que liga a camada Vulkan do MangoHud em todo jogo
//! Vulkan (inclui DXVK/VKD3D do Proton) a partir do próximo login.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Log sem linha nova há mais que isso = jogo fechado ou pausado no menu.
const VALIDADE: Duration = Duration::from_secs(3);
/// Logs mais velhos que isso são apagados (só os da nossa pasta).
const APAGAR_DEPOIS: Duration = Duration::from_secs(2 * 60);
/// Ao pegar um log já em andamento, começa só do fim dele.
const INICIO_MAXIMO: u64 = 64 * 1024;

const INICIO_BLOCO: &str = "# >>> open-turzx: FPS no display (gerado pelo app; desligue pelo app)";
const FIM_BLOCO: &str = "# <<< open-turzx";

/// Quadros novos desde a leitura anterior.
#[derive(Debug, Clone, PartialEq)]
pub struct Quadros {
    /// Nome do executável, como o MangoHud põe no arquivo (ex.: "Cyberpunk2077").
    pub jogo: String,
    /// Frame time de cada quadro novo, em ms, do mais antigo para o mais novo.
    pub frametimes: Vec<f32>,
}

/// Pasta própria para os logs.
///
/// Precisa ficar na pasta pessoal: jogos do Proton rodam num contêiner (pressure-vessel)
/// com `/run/user/<uid>` e `/tmp` próprios, e um log pedido ali nunca é gravado.
pub fn pasta_propria() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("open-turzx")
        .join("mangohud")
}

fn pasta_config() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

fn config_mangohud() -> Option<PathBuf> {
    Some(pasta_config()?.join("MangoHud").join("MangoHud.conf"))
}

/// Variável de ambiente da sessão (systemd `environment.d`, lido no login).
fn arquivo_ambiente() -> Option<PathBuf> {
    Some(pasta_config()?.join("environment.d").join("60-open-turzx-mangohud.conf"))
}

/// Estado da integração com o MangoHud.
#[derive(Debug, Clone, PartialEq)]
pub struct Integracao {
    /// O bloco do open-turzx está no MangoHud.conf.
    pub ativa: bool,
    /// Pasta onde procurar os logs (a do usuário, se ele já tiver uma).
    pub pasta: PathBuf,
}

pub fn integracao() -> Integracao {
    let texto = config_mangohud().and_then(|c| fs::read_to_string(c).ok()).unwrap_or_default();
    analisar_config(&texto)
}

fn analisar_config(texto: &str) -> Integracao {
    let ativa = texto.contains(INICIO_BLOCO);
    // Um output_folder do próprio usuário (fora do nosso bloco) tem prioridade.
    let mut dentro = false;
    let mut do_usuario = None;
    for linha in texto.lines() {
        let l = linha.trim();
        if l == INICIO_BLOCO {
            dentro = true;
        } else if l == FIM_BLOCO {
            dentro = false;
        } else if !dentro {
            if let Some(v) = l.strip_prefix("output_folder").map(str::trim).and_then(|r| r.strip_prefix('=')) {
                do_usuario = Some(PathBuf::from(v.trim()));
            }
        }
    }
    Integracao { ativa: ativa || do_usuario.is_some(), pasta: do_usuario.unwrap_or_else(pasta_propria) }
}

/// Liga ou desliga a integração: o bloco do open-turzx no MangoHud.conf (o resto do
/// arquivo fica intacto) e o `MANGOHUD=1` da sessão.
pub fn configurar(ligar: bool) -> std::io::Result<()> {
    let sem_pasta = || std::io::Error::other("pasta pessoal não encontrada");
    let caminho = config_mangohud().ok_or_else(sem_pasta)?;
    let atual = fs::read_to_string(&caminho).unwrap_or_default();
    let novo = editar_config(&atual, ligar, &pasta_propria());
    if novo != atual {
        if let Some(p) = caminho.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&caminho, novo)?;
    }

    let ambiente = arquivo_ambiente().ok_or_else(sem_pasta)?;
    if ligar {
        if let Some(p) = ambiente.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&ambiente, "# open-turzx: liga o MangoHud (invisível) nos jogos Vulkan para ler o FPS.\n# Desligue pelo app (Dispositivo → FPS dos jogos).\nMANGOHUD=1\n")?;
    } else if let Err(e) = fs::remove_file(&ambiente) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e);
        }
    }
    // Vale já para o que o systemd do usuário iniciar daqui em diante; o resto, no próximo login.
    let acao = if ligar { "set-environment" } else { "unset-environment" };
    let variavel = if ligar { "MANGOHUD=1" } else { "MANGOHUD" };
    let _ = std::process::Command::new("systemctl").args(["--user", acao, variavel]).status();
    Ok(())
}

/// Regrava o bloco do open-turzx (se existir) no formato desta versão do app.
pub fn atualizar_bloco() -> std::io::Result<()> {
    let Some(caminho) = config_mangohud() else { return Ok(()) };
    let atual = fs::read_to_string(&caminho).unwrap_or_default();
    if !atual.contains(INICIO_BLOCO) {
        return Ok(());
    }
    let novo = editar_config(&atual, true, &pasta_propria());
    if novo != atual {
        fs::write(caminho, novo)?;
    }
    Ok(())
}

/// `MANGOHUD=1` já está na sessão atual (senão, falta sair e entrar de novo).
pub fn mangohud_na_sessao() -> bool {
    std::env::var("MANGOHUD").is_ok_and(|v| v == "1")
}

fn editar_config(atual: &str, ligar: bool, pasta: &Path) -> String {
    // Remove o bloco antigo (se houver).
    let mut linhas = Vec::new();
    let mut dentro = false;
    for linha in atual.lines() {
        match linha.trim() {
            l if l == INICIO_BLOCO => dentro = true,
            l if l == FIM_BLOCO => dentro = false,
            _ if !dentro => linhas.push(linha.to_string()),
            _ => {}
        }
    }
    while linhas.last().is_some_and(|l| l.trim().is_empty()) {
        linhas.pop();
    }
    // Com um output_folder próprio do usuário, não há o que acrescentar.
    let tem_pasta = linhas.iter().any(|l| l.trim_start().starts_with("output_folder"));
    // Sem configuração própria, o overlay fica invisível (o usuário não usa o MangoHud
    // para ver nada). Com configuração própria, o visual dele é respeitado.
    let usa_overlay = linhas.iter().any(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
    if ligar && !tem_pasta {
        if !linhas.is_empty() {
            linhas.push(String::new());
        }
        linhas.push(INICIO_BLOCO.into());
        linhas.push(format!("output_folder={}", pasta.display()));
        linhas.push("autostart_log=1".into());
        // Uma linha por quadro: o gráfico de frame time mostra cada engasgo.
        linhas.push("log_interval=0".into());
        if !usa_overlay {
            linhas.push("fps_only".into());
            linhas.push("alpha=0".into());
            linhas.push("background_alpha=0".into());
        }
        linhas.push(FIM_BLOCO.into());
    }
    if linhas.is_empty() {
        String::new()
    } else {
        linhas.join("\n") + "\n"
    }
}

/// Lê os quadros novos do log mais recente. Barato: um `read_dir` e o trecho novo do arquivo.
pub struct LeitorFps {
    pasta: PathBuf,
    propria: bool,
    ultima_limpeza: Option<SystemTime>,
    /// Arquivo em leitura e até onde já foi lido.
    arquivo: Option<(PathBuf, u64)>,
    /// Linha incompleta do fim da última leitura.
    resto: String,
}

impl LeitorFps {
    pub fn new(pasta: PathBuf) -> Self {
        let propria = pasta == pasta_propria();
        if propria {
            let _ = fs::create_dir_all(&pasta);
        }
        Self { pasta, propria, ultima_limpeza: None, arquivo: None, resto: String::new() }
    }

    pub fn ler(&mut self) -> Option<Quadros> {
        let caminho = self.mais_recente()?;
        let mut f = fs::File::open(&caminho).ok()?;
        let tamanho = f.metadata().ok()?.len();
        let inicio = match &self.arquivo {
            Some((c, pos)) if *c == caminho && *pos <= tamanho => *pos,
            // Arquivo novo (ou recriado): começa do fim, descartando a primeira linha parcial.
            _ => {
                self.resto.clear();
                let pos = tamanho.saturating_sub(INICIO_MAXIMO);
                if pos > 0 {
                    self.resto.push('\u{0}');
                }
                pos
            }
        };
        f.seek(SeekFrom::Start(inicio)).ok()?;
        let mut novo = Vec::new();
        f.read_to_end(&mut novo).ok()?;
        self.arquivo = Some((caminho.clone(), inicio + novo.len() as u64));
        self.resto.push_str(&String::from_utf8_lossy(&novo));

        let mut frametimes = Vec::new();
        let completo = match self.resto.rfind('\n') {
            Some(i) => {
                let completo = self.resto[..i].to_string();
                self.resto = self.resto[i + 1..].to_string();
                completo
            }
            None => String::new(),
        };
        for (n, linha) in completo.lines().enumerate() {
            // Linha marcada com \0: começo cortado ao pegar o log pela metade.
            if n == 0 && linha.starts_with('\u{0}') {
                continue;
            }
            if let Some(ft) = frametime_da_linha(linha) {
                frametimes.push(ft);
            }
        }
        Some(Quadros { jogo: jogo_do_arquivo(&caminho), frametimes })
    }

    /// CSV com linha nova há menos de `VALIDADE`; de quebra, apaga logs velhos da nossa pasta.
    fn mais_recente(&mut self) -> Option<PathBuf> {
        let agora = SystemTime::now();
        // O MangoHud não cria a pasta: se alguém limpar o cache, ela volta para o próximo jogo.
        if self.propria && !self.pasta.is_dir() {
            let _ = fs::create_dir_all(&self.pasta);
        }
        let entradas = fs::read_dir(&self.pasta).ok()?;
        let mut recente: Option<(SystemTime, PathBuf)> = None;
        let limpar = self.propria && self.ultima_limpeza.is_none_or(|t| agora.duration_since(t).unwrap_or_default() > Duration::from_secs(30));
        for e in entradas.flatten() {
            let caminho = e.path();
            let nome = e.file_name().to_string_lossy().into_owned();
            if !nome.ends_with(".csv") {
                continue;
            }
            let Ok(modificado) = e.metadata().and_then(|m| m.modified()) else { continue };
            let idade = agora.duration_since(modificado).unwrap_or_default();
            if limpar && idade > APAGAR_DEPOIS {
                let _ = fs::remove_file(&caminho);
                continue;
            }
            if nome.ends_with("_summary.csv") || idade > VALIDADE {
                continue;
            }
            if recente.as_ref().is_none_or(|(t, _)| modificado > *t) {
                recente = Some((modificado, caminho));
            }
        }
        if limpar {
            self.ultima_limpeza = Some(agora);
        }
        // Dois programas gravando ao mesmo tempo: fica no que já está sendo lido
        // enquanto ele continuar ativo, em vez de pular entre os dois.
        if let Some((atual, _)) = &self.arquivo {
            let ativo = fs::metadata(atual)
                .and_then(|m| m.modified())
                .is_ok_and(|m| agora.duration_since(m).unwrap_or_default() <= VALIDADE);
            if ativo {
                return Some(atual.clone());
            }
        }
        recente.map(|(_, c)| c)
    }
}

/// Frame time (ms) de uma linha de dados: a 2ª coluna (`fps,frametime,...`).
fn frametime_da_linha(linha: &str) -> Option<f32> {
    let mut colunas = linha.split(',');
    let fps: f32 = colunas.next()?.trim().parse().ok()?;
    let ft: f32 = colunas.next()?.trim().parse().ok()?;
    // Sem frametime válido, usa o inverso do FPS.
    let ft = if ft > 0.0 { ft } else if fps > 0.0 { 1000.0 / fps } else { return None };
    (ft.is_finite() && ft < 5000.0).then_some(ft)
}

/// "Cyberpunk2077_2026-11-28_12-53-38.csv" → "Cyberpunk2077".
fn jogo_do_arquivo(caminho: &Path) -> String {
    let nome = caminho.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // Data e hora: os dois últimos blocos separados por '_'.
    let partes: Vec<&str> = nome.rsplitn(3, '_').collect();
    if partes.len() == 3 && partes[1].len() == 10 && partes[0].len() == 8 {
        partes[2].to_string()
    } else {
        nome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "os,cpu,gpu,ram,kernel,driver,cpuscheduler\n\
        Bazzite,AMD Ryzen 7 3700X,NVIDIA GeForce RTX 5060 Ti,32790440,7.3.5,,performance\n\
        fps,frametime,cpu_load,cpu_power,gpu_load\n\
        170.49,5.86,10.2,0,15\n\
        163.688,6.10,10.2,43.7,15\n\
        127.5";

    #[test]
    fn frametime_das_linhas() {
        assert_eq!(frametime_da_linha("170.49,5.86,10.2,0,15"), Some(5.86));
        assert_eq!(frametime_da_linha("100,0,1"), Some(10.0));
        assert_eq!(frametime_da_linha("fps,frametime,cpu_load"), None);
        assert_eq!(frametime_da_linha("Bazzite,AMD Ryzen"), None);
        assert_eq!(frametime_da_linha(""), None);
    }

    #[test]
    fn pasta_visivel_dentro_do_proton() {
        let p = pasta_propria();
        assert!(!p.starts_with("/run"), "{p:?}");
        assert!(p.ends_with("open-turzx/mangohud"));
    }

    #[test]
    fn atualiza_bloco_antigo() {
        let antigo = "# >>> open-turzx: FPS no display (gerado pelo app; desligue pelo app)\noutput_folder=/run/user/1000/open-turzx/mangohud\n# <<< open-turzx\n";
        let novo = editar_config(antigo, true, Path::new("/home/u/.cache/open-turzx/mangohud"));
        assert!(!novo.contains("/run/user"));
        assert!(novo.contains("output_folder=/home/u/.cache/open-turzx/mangohud"));
    }

    #[test]
    fn nome_do_jogo() {
        assert_eq!(jogo_do_arquivo(Path::new("/x/Cyberpunk2077_2026-11-28_12-53-38.csv")), "Cyberpunk2077");
        assert_eq!(jogo_do_arquivo(Path::new("/x/my_game_2026-11-28_12-53-38.csv")), "my_game");
        assert_eq!(jogo_do_arquivo(Path::new("/x/estranho.csv")), "estranho");
    }

    #[test]
    fn edita_config_sem_mexer_no_resto() {
        let pasta = Path::new("/home/u/.cache/open-turzx/mangohud");
        let original = "fps_only\nposition=top-right\n";
        let ligado = editar_config(original, true, pasta);
        assert!(ligado.starts_with(original));
        assert!(ligado.contains("output_folder=/home/u/.cache/open-turzx/mangohud\nautostart_log=1"));
        assert!(!ligado.contains("alpha=0"), "quem já usa o overlay continua vendo");
        let invisivel = editar_config("", true, pasta);
        assert!(invisivel.contains("alpha=0\nbackground_alpha=0"));
        assert_eq!(editar_config(&invisivel, false, pasta), "");
        assert_eq!(editar_config(&ligado, true, pasta), ligado, "ligar duas vezes não duplica");
        assert_eq!(editar_config(&ligado, false, pasta), original);
        assert_eq!(editar_config("", false, pasta), "");
        let i = analisar_config(&ligado);
        assert!(i.ativa);
        assert_eq!(i.pasta, pasta_propria());
    }

    #[test]
    fn respeita_pasta_do_usuario() {
        let cfg = "output_folder = /home/u/mangologs\n";
        assert_eq!(editar_config(cfg, true, Path::new("/x")), cfg, "não acrescenta outro output_folder");
        let i = analisar_config(cfg);
        assert!(i.ativa);
        assert_eq!(i.pasta, PathBuf::from("/home/u/mangologs"));
    }

    #[test]
    fn le_so_o_que_chegou() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("open-turzx-fps-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let arq = dir.join("vkcube_2026-11-28_12-53-38.csv");
        fs::write(&arq, CSV).unwrap(); // termina com "127.5" sem \n (linha incompleta)
        fs::write(dir.join("vkcube_2026-11-28_12-53-38_summary.csv"), "fps\n999\n").unwrap();
        let mut l = LeitorFps::new(dir.clone());
        let q = l.ler().unwrap();
        assert_eq!(q.jogo, "vkcube");
        assert_eq!(q.frametimes, vec![5.86, 6.10]);
        // O MangoHud completa a linha e escreve mais uma.
        let mut f = fs::OpenOptions::new().append(true).open(&arq).unwrap();
        write!(f, "0,7.84,1\n125,8.0,1\n").unwrap();
        let q = l.ler().unwrap();
        assert_eq!(q.frametimes, vec![7.84, 8.0]);
        assert_eq!(l.ler().unwrap().frametimes, Vec::<f32>::new());
        fs::remove_dir_all(&dir).unwrap();
    }
}
