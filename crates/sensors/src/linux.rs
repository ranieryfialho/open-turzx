//! Fontes específicas do Linux (sysfs e procfs).

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::{fabricante_curto, Disco, DiscoInfo, Gpu, RedeInfo};

/// Sensores de CPU conhecidos, em ordem de preferência: (driver hwmon, rótulos aceitos).
/// Sem rótulo (`&[]`), vale o primeiro `temp*_input` do driver.
const SENSORES_CPU: &[(&str, &[&str])] = &[
    ("k10temp", &["Tctl", "Tdie"]),
    ("zenpower", &["Tdie", "Tctl"]),
    ("coretemp", &["Package id 0"]),
    ("cpu_thermal", &[]),
];

fn ler_texto(caminho: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(caminho).ok().map(|s| s.trim().to_string())
}

fn ler_numero<T: std::str::FromStr>(caminho: impl AsRef<Path>) -> Option<T> {
    ler_texto(caminho)?.parse().ok()
}

/// Temperatura da CPU em °C e o rótulo do sensor usado.
pub fn temperatura_cpu() -> Option<(f32, String)> {
    let hwmons: Vec<_> = fs::read_dir("/sys/class/hwmon").ok()?.flatten().map(|e| e.path()).collect();
    for (driver, rotulos) in SENSORES_CPU {
        for h in hwmons.iter().filter(|h| ler_texto(h.join("name")).as_deref() == Some(driver)) {
            let mut entradas: Vec<_> = fs::read_dir(h)
                .ok()?
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("temp") && n.ends_with("_input"))
                .collect();
            entradas.sort();
            let rotulo_de = |entrada: &str| ler_texto(h.join(entrada.replace("_input", "_label")));
            let escolhida = if rotulos.is_empty() {
                entradas.first().cloned()
            } else {
                rotulos.iter().find_map(|r| entradas.iter().find(|e| rotulo_de(e).as_deref() == Some(*r)).cloned())
            };
            if let Some(entrada) = escolhida {
                if let Some(mili) = ler_numero::<i64>(h.join(&entrada)) {
                    let rotulo = rotulo_de(&entrada).unwrap_or_else(|| driver.to_string());
                    return Some((mili as f32 / 1000.0, rotulo));
                }
            }
        }
    }
    None
}

/// Interface da rota padrão (IPv4), pela tabela de `/proc/net/route`.
pub fn interface_padrao() -> Option<String> {
    let tabela = fs::read_to_string("/proc/net/route").ok()?;
    interface_da_tabela(&tabela)
}

pub(crate) fn interface_da_tabela(tabela: &str) -> Option<String> {
    tabela.lines().skip(1).find_map(|linha| {
        let campos: Vec<&str> = linha.split_whitespace().collect();
        (campos.len() > 2 && campos[1] == "00000000").then(|| campos[0].to_string())
    })
}

/// GPU AMD pelo sysfs do amdgpu (a primeira placa com `gpu_busy_percent`).
pub fn gpu_amd() -> Option<Gpu> {
    let mut placas: Vec<_> = fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("card") && !n.contains('-')))
        .collect();
    placas.sort();
    placas.into_iter().find_map(|placa| {
        let dev = placa.join("device");
        if ler_texto(dev.join("vendor")).as_deref() != Some("0x1002") {
            return None;
        }
        let uso = ler_numero::<f32>(dev.join("gpu_busy_percent"))?;
        let temperatura_c = fs::read_dir(dev.join("hwmon"))
            .ok()
            .and_then(|mut d| d.next())
            .and_then(|e| e.ok())
            .and_then(|e| ler_numero::<i64>(e.path().join("temp1_input")))
            .map(|m| m as f32 / 1000.0);
        Some(Gpu {
            nome: "GPU AMD".into(),
            uso: Some(uso),
            temperatura_c,
            vram_usada_bytes: ler_numero(dev.join("mem_info_vram_used")),
            vram_total_bytes: ler_numero(dev.join("mem_info_vram_total")),
        })
    })
}

/// Discos físicos com modelo, tamanho e tipo (SSD ou rotativo).
pub fn discos_info() -> Vec<DiscoInfo> {
    let Ok(entradas) = fs::read_dir("/sys/block") else { return Vec::new() };
    let mut discos: Vec<DiscoInfo> = entradas
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| eh_disco_fisico(n))
        .filter_map(|n| {
            let base = Path::new("/sys/block").join(&n);
            // `size` é sempre em setores de 512 bytes.
            let tamanho_bytes = ler_numero::<u64>(base.join("size"))? * 512;
            if tamanho_bytes == 0 {
                return None;
            }
            let modelo = ler_texto(base.join("device/model")).filter(|m| !m.is_empty()).unwrap_or_else(|| n.clone());
            let ssd = ler_numero::<u8>(base.join("queue/rotational")).map(|r| r == 0);
            Some(DiscoInfo { dispositivo: n, modelo, tamanho_bytes, ssd })
        })
        .collect();
    discos.sort_by(|a, b| a.dispositivo.cmp(&b.dispositivo));
    discos
}

pub fn rede_info(interface: &str) -> RedeInfo {
    let base = Path::new("/sys/class/net").join(interface);
    RedeInfo {
        interface: interface.to_string(),
        // -1 (sem link) não passa no parse para u32.
        velocidade_mbps: ler_numero::<u32>(base.join("speed")).filter(|v| *v > 0),
        sem_fio: base.join("wireless").exists(),
    }
}

pub fn placa_mae() -> Option<String> {
    let fabricante = ler_texto("/sys/class/dmi/id/board_vendor").filter(|s| !s.is_empty());
    let modelo = ler_texto("/sys/class/dmi/id/board_name").filter(|s| !s.is_empty())?;
    // "X470 GAMING PRO (MS-7B79)" → sem o código interno entre parênteses.
    let modelo = modelo.split(" (").next().unwrap_or(&modelo).to_string();
    Some(match fabricante {
        Some(f) => format!("{} {modelo}", fabricante_curto(&f)),
        None => modelo,
    })
}

/// Contadores de `/proc/diskstats` por disco físico: (setores lidos, setores escritos).
pub(crate) fn contadores_discos(texto: &str) -> HashMap<String, (u64, u64)> {
    texto
        .lines()
        .filter_map(|linha| {
            let c: Vec<&str> = linha.split_whitespace().collect();
            if c.len() < 10 || !eh_disco_fisico(c[2]) {
                return None;
            }
            Some((c[2].to_string(), (c[5].parse().ok()?, c[9].parse().ok()?)))
        })
        .collect()
}

/// Discos inteiros (não partições), sem zram, loop ou device-mapper.
fn eh_disco_fisico(nome: &str) -> bool {
    let sem_digitos_finais = nome.trim_end_matches(|c: char| c.is_ascii_digit());
    if nome.starts_with("nvme") || nome.starts_with("mmcblk") {
        // nvme0n1 é o disco; nvme0n1p2 é partição.
        !nome.contains('p') || !nome.rsplit_once('p').is_some_and(|(_, d)| d.chars().all(|c| c.is_ascii_digit()) && !d.is_empty())
    } else if ["sd", "vd", "hd", "xvd"].iter().any(|p| nome.starts_with(p)) {
        // sda é o disco; sda1 é partição.
        sem_digitos_finais == nome
    } else {
        false
    }
}

pub struct Estado {
    discos_antes: Option<HashMap<String, (u64, u64)>>,
}

impl Estado {
    pub fn new() -> Self {
        Self { discos_antes: None }
    }

    pub fn disco(&mut self, segundos: Option<f64>) -> Option<Disco> {
        let agora = contadores_discos(&fs::read_to_string("/proc/diskstats").ok()?);
        let antes = self.discos_antes.replace(agora.clone());
        if agora.is_empty() {
            return None;
        }
        let mut nomes: Vec<&String> = agora.keys().collect();
        nomes.sort();
        let nome = nomes.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" + ");
        let (antes, segundos) = match (antes, segundos) {
            (Some(a), Some(s)) => (a, s),
            _ => return Some(Disco { nome, leitura_bps: 0.0, escrita_bps: 0.0 }),
        };
        // Setores de 512 bytes, independentemente do tamanho físico do bloco.
        let (mut lidos, mut escritos) = (0u64, 0u64);
        for (disco, (l, e)) in &agora {
            if let Some((la, ea)) = antes.get(disco) {
                lidos += l.saturating_sub(*la);
                escritos += e.saturating_sub(*ea);
            }
        }
        Some(Disco { nome, leitura_bps: lidos as f64 * 512.0 / segundos, escrita_bps: escritos as f64 * 512.0 / segundos })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_discos_fisicos() {
        for d in ["nvme0n1", "sda", "sdb", "vda", "mmcblk0"] {
            assert!(eh_disco_fisico(d), "{d}");
        }
        for p in ["nvme0n1p1", "nvme0n1p12", "sda1", "zram0", "loop3", "dm-0", "mmcblk0p2", "sr0"] {
            assert!(!eh_disco_fisico(p), "{p}");
        }
    }

    #[test]
    fn le_diskstats() {
        let texto = "\
 259       0 nvme0n1 100 0 2000 0 50 0 4000 0 0 0 0
 259       1 nvme0n1p1 10 0 200 0 5 0 400 0 0 0 0
   8       0 sda 7 0 30 0 1 0 8 0 0 0 0
 252       0 zram0 1 0 9 0 1 0 9 0 0 0 0";
        let c = contadores_discos(texto);
        assert_eq!(c.len(), 2);
        assert_eq!(c["nvme0n1"], (2000, 4000));
        assert_eq!(c["sda"], (30, 8));
    }

    #[test]
    fn rota_padrao() {
        let tabela = "Iface\tDestination\tGateway\tFlags\n\
                      enp34s0\t0001A8C0\t00000000\t0001\n\
                      enp34s0\t00000000\t0101A8C0\t0003\n";
        assert_eq!(interface_da_tabela(tabela).as_deref(), Some("enp34s0"));
        assert_eq!(interface_da_tabela("Iface\tDestination\n"), None);
    }
}
