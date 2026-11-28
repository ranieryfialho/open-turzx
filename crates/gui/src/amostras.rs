//! De leituras (reais ou simuladas) para o que a interface e o display mostram.
//!
//! As duas fontes produzem o mesmo `Leituras` do crate de sensores, então os
//! cartões, os gráficos e o display passam pelo mesmo caminho nos dois modos.

use open_turzx_core::Textos;
use open_turzx_sensors::{tamanho_legivel, Cpu, Disco, DiscoInfo, Gpu, Hardware, Leituras, Memoria, Rede, RedeInfo, Sensores};

pub const HISTORICO: usize = 40;

/// Ordem dos cartões: CPU, GPU, memória, temperatura, disco, rede.
pub const N: usize = 6;

/// Pisos das escalas automáticas de disco e rede (bytes/s): evita que ruído
/// de poucos KB/s encha a barra.
const PISO_DISCO: f64 = 5e6;
const PISO_REDE: f64 = 1e6;

pub struct Cartao {
    pub rotulo: &'static str,
    pub valor: String,
    pub unidade: String,
    pub detalhe: String,
    /// Preenchimento da barra (0..1).
    pub fracao: f32,
}

enum Fonte {
    Real(Box<Sensores>),
    Simulada(Simulador),
}

pub struct Leitor {
    fonte: Fonte,
    hardware: Hardware,
    /// Valores brutos por cartão (%, fração, °C, bytes/s), do mais antigo ao mais novo.
    historico: Vec<[f64; N]>,
    ultima: Leituras,
}

impl Leitor {
    pub fn real() -> Self {
        let sensores = Sensores::new();
        let hardware = sensores.hardware();
        Self::com(Fonte::Real(Box::new(sensores)), hardware)
    }

    pub fn simulado() -> Self {
        let mut leitor = Self::com(Fonte::Simulada(Simulador::default()), hardware_simulado());
        // Gráficos já cheios nas capturas de tela.
        for _ in 0..HISTORICO {
            leitor.avancar();
        }
        leitor
    }

    fn com(fonte: Fonte, hardware: Hardware) -> Self {
        let mut leitor = Self { fonte, hardware, historico: Vec::with_capacity(HISTORICO + 1), ultima: Leituras::default() };
        leitor.avancar();
        leitor
    }

    /// RAM como vendida: o sistema enxerga um pouco menos que o instalado (31,3 de 32 GiB).
    fn ram_instalada_gb(&self) -> u64 {
        (self.hardware.ram_bytes as f64 / 1024f64.powi(3)).ceil() as u64
    }

    pub fn avancar(&mut self) {
        self.ultima = match &mut self.fonte {
            Fonte::Real(s) => s.ler(),
            Fonte::Simulada(s) => s.ler(),
        };
        self.historico.push(brutos(&self.ultima));
        if self.historico.len() > HISTORICO {
            self.historico.remove(0);
        }
    }

    /// Fundo de escala atual de cada cartão (disco e rede se ajustam ao pico recente).
    fn escala(&self, i: usize) -> f64 {
        let pico = |piso: f64| self.historico.iter().map(|b| b[i]).fold(piso, f64::max);
        match i {
            0 | 1 => 100.0,
            2 => 1.0,
            3 => 100.0,
            4 => pico(PISO_DISCO),
            _ => pico(PISO_REDE),
        }
    }

    /// Série normalizada (0..1) para o gráfico do cartão `i`.
    pub fn serie(&self, i: usize) -> Vec<f32> {
        let escala = self.escala(i);
        self.historico.iter().map(|b| (b[i] / escala).clamp(0.0, 1.0) as f32).collect()
    }

    pub fn fracao(&self, i: usize) -> f32 {
        self.serie(i).last().copied().unwrap_or(0.0)
    }

    pub fn cartoes(&self) -> [Cartao; N] {
        let l = &self.ultima;
        let (cpu, mem) = (&l.cpu, &l.memoria);
        let gpu = l.gpu.as_ref();
        let (disco, und_disco) = taxa(l.disco.as_ref().map_or(0.0, |d| d.leitura_bps + d.escrita_bps));
        let (rede, und_rede) = taxa(l.rede.as_ref().map_or(0.0, |r| r.recebido_bps + r.enviado_bps));
        let traco = || "—".to_string();
        let hw = &self.hardware;
        let detalhe_cpu = match cpu.frequencia_mhz {
            0 => hw.cpu.clone(),
            f => format!("{} · {} GHz", hw.cpu, br(f as f64 / 1000.0, 1)),
        };
        let detalhe_gpu = match gpu {
            Some(g) => match g.temperatura_c {
                Some(t) => format!("{} · {} °C", g.nome, br(t as f64, 0)),
                None => g.nome.clone(),
            },
            None => "não detectada".into(),
        };
        let gb = |b: u64| b as f64 / 1024f64.powi(3);
        [
            Cartao { rotulo: "CPU", valor: br(cpu.uso as f64, 0), unidade: "%".into(), detalhe: detalhe_cpu, fracao: self.fracao(0) },
            Cartao {
                rotulo: "GPU",
                valor: gpu.and_then(|g| g.uso).map_or_else(traco, |u| br(u as f64, 0)),
                unidade: if gpu.and_then(|g| g.uso).is_some() { "%".into() } else { String::new() },
                detalhe: detalhe_gpu,
                fracao: self.fracao(1),
            },
            Cartao {
                rotulo: "Memória",
                valor: br(gb(mem.usada_bytes), 1),
                unidade: "GB".into(),
                detalhe: format!("de {} GB", self.ram_instalada_gb().max(gb(mem.total_bytes).round() as u64)),
                fracao: self.fracao(2),
            },
            Cartao {
                rotulo: "Temp. CPU",
                valor: cpu.temperatura_c.map_or_else(traco, |t| br(t as f64, 0)),
                unidade: if cpu.temperatura_c.is_some() { "°C".into() } else { String::new() },
                detalhe: if cpu.temperatura_c.is_some() { cpu.sensor_temperatura.clone() } else { "sem sensor".into() },
                fracao: self.fracao(3),
            },
            Cartao {
                rotulo: "Disco",
                valor: disco,
                unidade: und_disco.into(),
                detalhe: match hw.discos.as_slice() {
                    [] => l.disco.as_ref().map_or_else(|| "sem dados".into(), |d| d.nome.clone()),
                    [d] => d.modelo.clone(),
                    varios => format!("{} discos", varios.len()),
                },
                fracao: self.fracao(4),
            },
            Cartao {
                rotulo: "Rede",
                valor: rede,
                unidade: und_rede.into(),
                detalhe: match (&l.rede, &hw.rede) {
                    (Some(r), Some(info)) if info.interface == r.interface => match info.velocidade_mbps {
                        Some(v) if v >= 1000 => format!("{} · {} Gbps", r.interface, br(v as f64 / 1000.0, if v % 1000 == 0 { 0 } else { 1 })),
                        Some(v) => format!("{} · {v} Mbps", r.interface),
                        None => r.interface.clone(),
                    },
                    (Some(r), _) => r.interface.clone(),
                    (None, _) => "sem dados".into(),
                },
                fracao: self.fracao(5),
            },
        ]
    }

    /// Textos do display (mesmos valores dos cartões, em formato compacto).
    pub fn textos_display(&self) -> Textos {
        let c = self.cartoes();
        let junto = |c: &Cartao| if c.unidade.is_empty() || c.unidade == "%" { format!("{}{}", c.valor, c.unidade) } else { format!("{} {}", c.valor, c.unidade) };
        Textos {
            cpu: junto(&c[0]),
            cpu_extra: if c[3].unidade.is_empty() { String::new() } else { junto(&c[3]) },
            gpu: junto(&c[1]),
            gpu_extra: self
                .ultima
                .gpu
                .as_ref()
                .and_then(|g| g.temperatura_c)
                .map_or_else(String::new, |t| format!("{} °C", br(t as f64, 0))),
            ram: junto(&c[2]),
            disk: junto(&c[4]),
            net: junto(&c[5]),
            rotulo_cpu: self.hardware.cpu.clone(),
            rotulo_gpu: self.hardware.gpu.clone().unwrap_or_default(),
            rotulo_ram: format!("RAM · {} GB", self.ram_instalada_gb()),
            rotulo_disco: match self.hardware.discos.as_slice() {
                [] => String::new(),
                [d] => format!("Disco · {}", d.modelo),
                varios => format!("Discos · {}", varios.len()),
            },
            rotulo_rede: self.hardware.rede.as_ref().map_or_else(String::new, |r| format!("Rede · {}", r.interface)),
        }
    }

    /// Linhas do cartão "Meu computador" (rótulo, valor).
    pub fn ficha(&self, uptime_s: u64) -> Vec<(String, String)> {
        let hw = &self.hardware;
        let mut linhas = vec![(
            "Processador".to_string(),
            match (hw.nucleos, hw.threads) {
                (0, _) => hw.cpu.clone(),
                (n, t) => format!("{} · {n} núcleos, {t} threads", hw.cpu),
            },
        )];
        if let Some(gpu) = &hw.gpu {
            let vram = hw.vram_bytes.map(|v| format!(" · {} GB", (v as f64 / 1024f64.powi(3)).round())).unwrap_or_default();
            linhas.push(("Placa de vídeo".into(), format!("{gpu}{vram}")));
        }
        linhas.push(("Memória".into(), format!("{} GB", self.ram_instalada_gb())));
        if let Some(placa) = &hw.placa_mae {
            linhas.push(("Placa-mãe".into(), placa.clone()));
        }
        for (i, d) in hw.discos.iter().enumerate() {
            let tipo = match d.ssd {
                Some(true) => " · SSD",
                Some(false) => " · HD",
                None => "",
            };
            let rotulo = if i == 0 { "Armazenamento" } else { "" };
            linhas.push((rotulo.into(), format!("{} · {}{tipo}", d.modelo, tamanho_legivel(d.tamanho_bytes))));
        }
        if let Some(r) = &hw.rede {
            let tipo = if r.sem_fio { "Wi-Fi" } else { "cabeada" };
            let velocidade = r.velocidade_mbps.map(|v| if v >= 1000 { format!(" · {} Gbps", v / 1000) } else { format!(" · {v} Mbps") }).unwrap_or_default();
            linhas.push(("Rede".into(), format!("{} · {tipo}{velocidade}", r.interface)));
        }
        let kernel = hw.kernel.split('-').next().unwrap_or(&hw.kernel);
        linhas.push(("Sistema".into(), if kernel.is_empty() { hw.sistema.clone() } else { format!("{} · kernel {kernel}", hw.sistema) }));
        if !hw.host.is_empty() {
            linhas.push(("Nome".into(), hw.host.clone()));
        }
        let (d, h, m) = (uptime_s / 86_400, uptime_s % 86_400 / 3_600, uptime_s % 3_600 / 60);
        linhas.push(("Ligado há".into(), if d > 0 { format!("{d} d {h} h") } else { format!("{h} h {m} min") }));
        linhas
    }
}

fn brutos(l: &Leituras) -> [f64; N] {
    let mem = if l.memoria.total_bytes > 0 { l.memoria.usada_bytes as f64 / l.memoria.total_bytes as f64 } else { 0.0 };
    [
        l.cpu.uso as f64,
        l.gpu.as_ref().and_then(|g| g.uso).unwrap_or(0.0) as f64,
        mem,
        l.cpu.temperatura_c.unwrap_or(0.0) as f64,
        l.disco.as_ref().map_or(0.0, |d| d.leitura_bps + d.escrita_bps),
        l.rede.as_ref().map_or(0.0, |r| r.recebido_bps + r.enviado_bps),
    ]
}

/// Número no formato brasileiro (vírgula decimal).
pub fn br(valor: f64, casas: usize) -> String {
    format!("{valor:.casas$}").replace('.', ",")
}

/// Taxa em bytes/s → ("12,3", "MB/s") ou ("850", "KB/s").
fn taxa(bps: f64) -> (String, &'static str) {
    if bps >= 1e6 {
        let mb = bps / 1e6;
        (br(mb, if mb < 10.0 { 1 } else { 0 }), "MB/s")
    } else {
        (br(bps / 1e3, 0), "KB/s")
    }
}

fn hardware_simulado() -> Hardware {
    Hardware {
        cpu: "Ryzen 7 7700X".into(),
        cpu_completo: "AMD Ryzen 7 7700X 8-Core Processor".into(),
        nucleos: 8,
        threads: 16,
        gpu: Some("RTX 4070".into()),
        vram_bytes: Some(12 * 1024u64.pow(3)),
        ram_bytes: 32 * 1024u64.pow(3),
        discos: vec![DiscoInfo { dispositivo: "nvme0n1".into(), modelo: "Samsung 990 PRO".into(), tamanho_bytes: 2_000_398_934_016, ssd: Some(true) }],
        rede: Some(RedeInfo { interface: "enp5s0".into(), velocidade_mbps: Some(2500), sem_fio: false }),
        placa_mae: Some("ASUS TUF B650-PLUS".into()),
        sistema: "Fedora Linux 45".into(),
        kernel: "7.3.0".into(),
        host: "desktop".into(),
    }
}

/// Leituras plausíveis para capturas de tela e para o modo demonstração.
#[derive(Default)]
struct Simulador {
    t: f32,
    semente: u32,
}

impl Simulador {
    fn ruido(&mut self) -> f32 {
        if self.semente == 0 {
            self.semente = 0x9e37_79b9;
        }
        self.semente ^= self.semente << 13;
        self.semente ^= self.semente >> 17;
        self.semente ^= self.semente << 5;
        self.semente as f32 / u32::MAX as f32 - 0.5
    }

    fn ler(&mut self) -> Leituras {
        self.t += 1.0;
        let t = self.t;
        let onda = |fase: f32, freq: f32| 0.5 + 0.5 * (t * freq + fase).sin();
        let n: [f32; 6] = std::array::from_fn(|_| self.ruido());
        let p = |v: f32| v.clamp(0.0, 1.0);
        let cpu = p(0.15 + 0.55 * onda(0.0, 0.21) + 0.15 * n[0]);
        let gpu = p(0.10 + 0.70 * onda(1.3, 0.09) + 0.10 * n[1]);
        let mem = p(0.42 + 0.08 * onda(2.0, 0.03) + 0.02 * n[2]);
        let disco = p(onda(3.0, 0.5).powi(4) + 0.10 * n[4].abs()) as f64 * 550e6;
        let rede = p(0.20 + 0.60 * onda(0.7, 0.33).powi(2) + 0.10 * n[5]) as f64 * 50e6;
        let total = 32 * 1024u64.pow(3);
        Leituras {
            cpu: Cpu {
                nome: "CPU simulada".into(),
                nucleos: 8,
                threads: 16,
                uso: cpu * 100.0,
                frequencia_mhz: 4200,
                temperatura_c: Some(30.0 + p(0.30 + 0.45 * onda(0.4, 0.21) + 0.05 * n[3]) * 65.0),
                sensor_temperatura: "Tctl".into(),
            },
            memoria: Memoria { usada_bytes: (mem as f64 * total as f64) as u64, total_bytes: total },
            gpu: Some(Gpu {
                nome: "RTX 4070".into(),
                uso: Some(gpu * 100.0),
                temperatura_c: Some(38.0 + gpu * 40.0),
                vram_usada_bytes: None,
                vram_total_bytes: None,
            }),
            disco: Some(Disco { nome: "nvme0n1".into(), leitura_bps: disco * 0.7, escrita_bps: disco * 0.3 }),
            rede: Some(Rede { interface: "enp5s0".into(), recebido_bps: rede * 0.8, enviado_bps: rede * 0.2 }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taxas_em_kb_e_mb() {
        assert_eq!(taxa(850_000.0), ("850".into(), "KB/s"));
        assert_eq!(taxa(1_234_567.0), ("1,2".into(), "MB/s"));
        assert_eq!(taxa(55_000_000.0), ("55".into(), "MB/s"));
        assert_eq!(taxa(0.0), ("0".into(), "KB/s"));
    }

    #[test]
    fn escala_de_rede_acompanha_o_pico() {
        let mut leitor = Leitor::simulado();
        leitor.historico = vec![[0.0, 0.0, 0.0, 0.0, 0.0, 2e6], [0.0, 0.0, 0.0, 0.0, 0.0, 4e6]];
        assert_eq!(leitor.serie(5), vec![0.5, 1.0]);
        // Abaixo do piso, a barra não enche com ruído.
        leitor.historico = vec![[0.0, 0.0, 0.0, 0.0, 0.0, 5e4]];
        assert!(leitor.serie(5)[0] < 0.06);
    }

    #[test]
    fn sem_gpu_e_sem_temperatura_mostram_traco() {
        let mut leitor = Leitor::simulado();
        leitor.ultima.gpu = None;
        leitor.ultima.cpu.temperatura_c = None;
        let c = leitor.cartoes();
        assert_eq!((c[1].valor.as_str(), c[1].detalhe.as_str()), ("—", "não detectada"));
        assert_eq!((c[3].valor.as_str(), c[3].unidade.as_str()), ("—", ""));
        assert_eq!(leitor.textos_display().cpu_extra, "");
        assert_eq!(leitor.textos_display().gpu, "—");
    }
}
