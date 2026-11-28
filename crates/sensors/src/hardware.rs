//! Identificação do hardware (lida uma vez): modelos, totais e sistema.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiscoInfo {
    /// Nome do dispositivo (ex.: "nvme0n1", "C:").
    pub dispositivo: String,
    pub modelo: String,
    pub tamanho_bytes: u64,
    /// `Some(true)` SSD, `Some(false)` disco rotativo, `None` desconhecido.
    pub ssd: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RedeInfo {
    pub interface: String,
    pub velocidade_mbps: Option<u32>,
    pub sem_fio: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hardware {
    /// Nome curto (ex.: "Ryzen 7 3700X").
    pub cpu: String,
    /// Nome completo informado pelo processador.
    pub cpu_completo: String,
    pub nucleos: usize,
    pub threads: usize,
    pub gpu: Option<String>,
    pub vram_bytes: Option<u64>,
    pub ram_bytes: u64,
    pub discos: Vec<DiscoInfo>,
    pub rede: Option<RedeInfo>,
    pub placa_mae: Option<String>,
    /// Ex.: "Bazzite 45".
    pub sistema: String,
    pub kernel: String,
    pub host: String,
}

/// Encurta o nome comercial do processador.
/// "AMD Ryzen 7 3700X 8-Core Processor" → "Ryzen 7 3700X";
/// "Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz" → "Core i7-9700K".
pub fn nome_curto_cpu(nome: &str) -> String {
    let mut s = nome.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace("(r)", "");
    if let Some(i) = s.find(" @") {
        s.truncate(i);
    }
    for sufixo in [" with Radeon Graphics", " w/ Radeon Graphics", " Processor", " CPU"] {
        if let Some(i) = s.find(sufixo) {
            s.truncate(i);
        }
    }
    let palavras: Vec<&str> = s
        .split_whitespace()
        .filter(|p| !matches!(*p, "AMD" | "Intel" | "Gen"))
        // "13th", "12th"... da geração Intel
        .filter(|p| !(p.ends_with("th") && p[..p.len() - 2].chars().all(|c| c.is_ascii_digit()) && p.len() > 2))
        // "8-Core", "12-Core", "Six-Core"
        .filter(|p| !p.to_lowercase().ends_with("-core"))
        .collect();
    let curto = palavras.join(" ");
    if curto.is_empty() {
        nome.trim().to_string()
    } else {
        curto
    }
}

/// Nome curto do fabricante da placa-mãe.
pub fn fabricante_curto(fabricante: &str) -> String {
    let f = fabricante.to_lowercase();
    let conhecidos = [
        ("micro-star", "MSI"),
        ("asustek", "ASUS"),
        ("gigabyte", "Gigabyte"),
        ("asrock", "ASRock"),
        ("biostar", "Biostar"),
        ("dell", "Dell"),
        ("lenovo", "Lenovo"),
        ("hewlett", "HP"),
    ];
    conhecidos
        .iter()
        .find(|(chave, _)| f.contains(chave))
        .map(|(_, curto)| curto.to_string())
        .unwrap_or_else(|| fabricante.trim().trim_end_matches(", Inc.").trim_end_matches(" Co., Ltd.").to_string())
}

/// "128 GB", "1 TB", "8 GB" (base 1000, como os fabricantes).
pub fn tamanho_legivel(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e12 {
        let tb = b / 1e12;
        if (tb - tb.round()).abs() < 0.05 {
            format!("{:.0} TB", tb)
        } else {
            format!("{:.1} TB", tb).replace('.', ",")
        }
    } else {
        format!("{:.0} GB", b / 1e9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_de_cpu() {
        assert_eq!(nome_curto_cpu("AMD Ryzen 7 3700X 8-Core Processor"), "Ryzen 7 3700X");
        assert_eq!(nome_curto_cpu("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz"), "Core i7-9700K");
        assert_eq!(nome_curto_cpu("13th Gen Intel(R) Core(TM) i5-13600K"), "Core i5-13600K");
        assert_eq!(nome_curto_cpu("AMD Ryzen 5 5600G with Radeon Graphics"), "Ryzen 5 5600G");
        assert_eq!(nome_curto_cpu("Apple M2"), "Apple M2");
        assert_eq!(nome_curto_cpu(""), "");
    }

    #[test]
    fn fabricantes() {
        assert_eq!(fabricante_curto("Micro-Star International Co., Ltd."), "MSI");
        assert_eq!(fabricante_curto("ASUSTeK COMPUTER INC."), "ASUS");
        assert_eq!(fabricante_curto("Framework"), "Framework");
    }

    #[test]
    fn tamanhos() {
        assert_eq!(tamanho_legivel(1_024_209_543_168), "1 TB");
        assert_eq!(tamanho_legivel(2_000_398_934_016), "2 TB");
        assert_eq!(tamanho_legivel(512_110_190_592), "512 GB");
        assert_eq!(tamanho_legivel(1_500_000_000_000), "1,5 TB");
    }
}
