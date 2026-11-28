//! Jogos do Steam abertos sem o MangoHud: neles não há de onde ler o FPS.
//!
//! O Steam abre cada jogo sob um processo `reaper SteamLaunch AppId=N`. Se, passado o
//! tempo de abertura, algum processo dessa árvore já desenha (Vulkan/OpenGL) e nenhum
//! carregou o MangoHud, faltam o [`COMANDO`] no jogo ou o `MANGOHUD=1` na sessão.
//!
//! Só lê o `/proc`: fora do Linux não encontra nada.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Texto para as opções de inicialização do jogo no Steam.
pub const COMANDO: &str = "mangohud %command%";

/// Tempo para o jogo abrir antes de concluir que o MangoHud não entrou.
const ABERTURA_S: f64 = 25.0;
/// Unidade do `starttime` de `/proc/<pid>/stat` (USER_HZ).
const TIQUES_POR_S: f64 = 100.0;
/// Bibliotecas que indicam um processo desenhando na tela.
const GRAFICAS: [&str; 4] = ["libvulkan.so", "libGL.so", "libGLX.so", "libEGL.so"];

/// Nome do jogo do Steam que está rodando sem o MangoHud, se houver.
pub fn jogo_sem_mangohud() -> Option<String> {
    procurar(Path::new("/proc"))
}

/// O programa `mangohud` existe. Sem ele, o [`COMANDO`] impediria o jogo de abrir.
pub fn mangohud_instalado() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("mangohud").is_file()))
}

struct Processo {
    pai: u32,
    inicio_s: f64,
}

fn procurar(proc: &Path) -> Option<String> {
    // Primeiro só as linhas de comando: sem jogo aberto, a busca para aqui.
    let jogos: Vec<(u32, String, Vec<String>)> = pids(proc)
        .filter_map(|pid| {
            let args = argumentos(proc, pid);
            let id = appid(&args)?;
            Some((pid, id, args))
        })
        .collect();
    if jogos.is_empty() {
        return None;
    }
    let ligado_ha: f64 = fs::read_to_string(proc.join("uptime")).ok()?.split_whitespace().next()?.parse().ok()?;
    let processos: HashMap<u32, Processo> = pids(proc).filter_map(|pid| Some((pid, processo(proc, pid)?))).collect();

    for (raiz, id, args) in jogos {
        if processos.get(&raiz).is_none_or(|p| ligado_ha - p.inicio_s < ABERTURA_S) {
            continue;
        }
        let (mut desenha, mut mangohud) = (false, false);
        for pid in descendentes(&processos, raiz) {
            // Processos que não deixam ler o mapa (ou já saíram) não contam.
            let Ok(mapas) = fs::read(proc.join(pid.to_string()).join("maps")) else { continue };
            let mapas = String::from_utf8_lossy(&mapas);
            desenha |= GRAFICAS.iter().any(|b| mapas.contains(b));
            mangohud |= mapas.contains("libMangoHud");
        }
        if desenha && !mangohud {
            return Some(nome_do_jogo(&id, &args));
        }
    }
    None
}

fn pids(proc: &Path) -> impl Iterator<Item = u32> {
    fs::read_dir(proc).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok())
}

fn argumentos(proc: &Path, pid: u32) -> Vec<String> {
    let bruto = fs::read(proc.join(pid.to_string()).join("cmdline")).unwrap_or_default();
    bruto.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
}

/// `AppId` quando a linha de comando é o `reaper` do Steam abrindo um jogo.
fn appid(args: &[String]) -> Option<String> {
    if !args.first()?.ends_with("reaper") {
        return None;
    }
    let proprios = || args.iter().take_while(|a| *a != "--");
    if !proprios().any(|a| a == "SteamLaunch") {
        return None;
    }
    proprios().find_map(|a| a.strip_prefix("AppId=")).map(str::to_string)
}

fn processo(proc: &Path, pid: u32) -> Option<Processo> {
    let stat = fs::read_to_string(proc.join(pid.to_string()).join("stat")).ok()?;
    // O nome do processo pode ter espaços e parênteses: os campos começam após o último ")".
    let campos: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some(Processo { pai: campos.get(1)?.parse().ok()?, inicio_s: campos.get(19)?.parse::<f64>().ok()? / TIQUES_POR_S })
}

fn descendentes(processos: &HashMap<u32, Processo>, raiz: u32) -> Vec<u32> {
    let mut filhos: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, p) in processos {
        filhos.entry(p.pai).or_default().push(*pid);
    }
    let mut arvore = vec![raiz];
    let mut i = 0;
    while i < arvore.len() {
        if let Some(f) = filhos.remove(&arvore[i]) {
            arvore.extend(f);
        }
        i += 1;
    }
    arvore.split_off(1)
}

/// Nome do jogo no `appmanifest` da biblioteca do Steam citada na linha de comando.
fn nome_do_jogo(id: &str, args: &[String]) -> String {
    args.iter()
        .filter_map(|a| a.split_once("/steamapps/"))
        .filter_map(|(biblioteca, _)| fs::read_to_string(format!("{biblioteca}/steamapps/appmanifest_{id}.acf")).ok())
        .find_map(|texto| nome_do_manifesto(&texto))
        .unwrap_or_else(|| "Jogo do Steam".to_string())
}

/// Valor de `"name"` no formato do Steam (`"name"` e o valor entre aspas na mesma linha).
fn nome_do_manifesto(texto: &str) -> Option<String> {
    texto.lines().find_map(|l| {
        let mut partes = l.split('"').skip(1).step_by(2);
        (partes.next()? == "name").then(|| partes.next().map(str::to_string))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Um `/proc` de mentira, com a biblioteca do Steam junto.
    struct Falso(PathBuf);

    impl Falso {
        fn novo(nome: &str) -> Self {
            let raiz = std::env::temp_dir().join(format!("open-turzx-jogos-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&raiz);
            fs::create_dir_all(raiz.join("steamapps")).unwrap();
            fs::write(raiz.join("uptime"), "1000.00 5000.00\n").unwrap();
            fs::write(raiz.join("steamapps/appmanifest_42.acf"), "\"AppState\"\n{\n\t\"appid\"\t\t\"42\"\n\t\"name\"\t\t\"Jogo Teste\"\n}\n").unwrap();
            Self(raiz)
        }

        fn processo(&self, pid: u32, pai: u32, inicio_s: u64, args: &[&str], mapas: &str) {
            let pasta = self.0.join(pid.to_string());
            fs::create_dir_all(&pasta).unwrap();
            let zeros = "0 ".repeat(17);
            fs::write(pasta.join("stat"), format!("{pid} (um (nome) x) S {pai} {zeros}{} 0\n", inicio_s * 100)).unwrap();
            fs::write(pasta.join("cmdline"), args.join("\0")).unwrap();
            fs::write(pasta.join("maps"), mapas).unwrap();
        }

        fn reaper(&self, inicio_s: u64) {
            let jogo = format!("{}/steamapps/common/Teste/jogo", self.0.display());
            self.processo(10, 1, inicio_s, &["/s/reaper", "SteamLaunch", "AppId=42", "--", &jogo], "");
        }
    }

    impl Drop for Falso {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const VULKAN: &str = "7f00 r-xp 0 0 0 /usr/lib64/libvulkan.so.1\n";
    const COM_MANGOHUD: &str = "7f00 r-xp 0 0 0 /usr/lib64/mangohud/libMangoHud.so\n";

    #[test]
    fn jogo_sem_o_mangohud_pelo_nome() {
        let f = Falso::novo("sem");
        f.reaper(100);
        f.processo(11, 10, 101, &["pv-adverb"], "");
        f.processo(12, 11, 102, &["jogo.exe"], VULKAN);
        assert_eq!(procurar(&f.0).as_deref(), Some("Jogo Teste"));
    }

    #[test]
    fn com_o_mangohud_nao_avisa() {
        let f = Falso::novo("com");
        f.reaper(100);
        f.processo(11, 10, 101, &["jogo.exe"], &format!("{VULKAN}{COM_MANGOHUD}"));
        assert_eq!(procurar(&f.0), None);
    }

    #[test]
    fn espera_o_jogo_abrir_e_desenhar() {
        let abrindo = Falso::novo("abrindo");
        abrindo.reaper(990);
        abrindo.processo(11, 10, 991, &["jogo.exe"], VULKAN);
        assert_eq!(procurar(&abrindo.0), None);

        let sem_tela = Falso::novo("sem-tela");
        sem_tela.reaper(100);
        sem_tela.processo(11, 10, 101, &["instalador"], "");
        // Um programa fora da árvore do jogo não conta.
        sem_tela.processo(20, 1, 101, &["navegador"], VULKAN);
        assert_eq!(procurar(&sem_tela.0), None);
    }

    #[test]
    fn reconhece_so_o_reaper_do_steam() {
        let a = |v: &[&str]| appid(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(a(&["/x/reaper", "SteamLaunch", "AppId=7", "--", "jogo"]).as_deref(), Some("7"));
        assert_eq!(a(&["bash", "-c", "reaper SteamLaunch AppId=7"]), None);
        assert_eq!(a(&["/x/reaper", "--", "SteamLaunch", "AppId=7"]), None);
    }
}
