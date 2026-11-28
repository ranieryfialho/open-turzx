//! Sensores do computador: CPU, GPU, memória, temperatura, disco e rede.
//!
//! Fontes:
//! - `sysinfo` (multiplataforma): uso e frequência da CPU, memória, rede e,
//!   fora do Linux, disco.
//! - NVML (`libnvidia-ml`, carregada em tempo de execução): GPUs NVIDIA no
//!   Linux e no Windows.
//! - Linux: temperatura da CPU pelo hwmon (k10temp, zenpower, coretemp),
//!   I/O por disco físico em `/proc/diskstats` (subvolumes btrfs não contam
//!   em dobro) e GPUs AMD pelo sysfs.
//!
//! Taxas (uso da CPU, MB/s) são diferenças entre leituras: chame [`Sensores::ler`]
//! em intervalo regular (1 s). A primeira leitura de cada taxa vem zerada.

use std::time::Instant;

use sysinfo::{CpuRefreshKind, MemoryRefreshKind, Networks, RefreshKind, System};

pub mod fps;
mod hardware;
pub mod jogos;
#[cfg(target_os = "linux")]
mod linux;

pub use hardware::{fabricante_curto, nome_curto_cpu, tamanho_legivel, DiscoInfo, Hardware, RedeInfo};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cpu {
    pub nome: String,
    pub nucleos: usize,
    pub threads: usize,
    /// Uso médio de todos os núcleos (0–100).
    pub uso: f32,
    /// Frequência média atual, em MHz.
    pub frequencia_mhz: u64,
    /// Temperatura do encapsulamento, quando o sistema informa.
    pub temperatura_c: Option<f32>,
    /// De onde veio a temperatura (ex.: "Tctl", "Package id 0").
    pub sensor_temperatura: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Memoria {
    pub usada_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gpu {
    pub nome: String,
    pub uso: Option<f32>,
    pub temperatura_c: Option<f32>,
    pub vram_usada_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disco {
    /// Discos somados (ex.: "nvme0n1 + sda").
    pub nome: String,
    pub leitura_bps: f64,
    pub escrita_bps: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rede {
    pub interface: String,
    pub recebido_bps: f64,
    pub enviado_bps: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Leituras {
    pub cpu: Cpu,
    pub memoria: Memoria,
    pub gpu: Option<Gpu>,
    pub disco: Option<Disco>,
    pub rede: Option<Rede>,
}

pub struct Sensores {
    sistema: System,
    redes: Networks,
    nvml: Option<nvml_wrapper::Nvml>,
    nome_cpu: String,
    nucleos: usize,
    ultima: Option<Instant>,
    #[cfg(target_os = "linux")]
    linux: linux::Estado,
    #[cfg(not(target_os = "linux"))]
    discos: sysinfo::Disks,
}

impl Default for Sensores {
    fn default() -> Self {
        Self::new()
    }
}

impl Sensores {
    pub fn new() -> Self {
        let sistema = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::nothing().with_cpu_usage().with_frequency())
                .with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        let nome_cpu = sistema.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
        Self {
            nucleos: System::physical_core_count().unwrap_or(0),
            nome_cpu,
            sistema,
            redes: Networks::new_with_refreshed_list(),
            // Sem driver NVIDIA (ou sem GPU NVIDIA), simplesmente não há GPU por NVML.
            nvml: nvml_wrapper::Nvml::init().ok(),
            ultima: None,
            #[cfg(target_os = "linux")]
            linux: linux::Estado::new(),
            #[cfg(not(target_os = "linux"))]
            discos: sysinfo::Disks::new_with_refreshed_list(),
        }
    }

    /// Modelos e totais do computador. Barato o bastante para chamar quando
    /// precisar, mas não muda durante a execução.
    pub fn hardware(&self) -> Hardware {
        let gpu = self.gpu_nvidia();
        #[cfg(target_os = "linux")]
        let gpu = gpu.or_else(linux::gpu_amd);
        #[cfg(target_os = "linux")]
        let (discos, rede, placa_mae) = (linux::discos_info(), linux::interface_padrao().map(|i| linux::rede_info(&i)), linux::placa_mae());
        #[cfg(not(target_os = "linux"))]
        let (discos, rede, placa_mae) = (
            self.discos_info(),
            self.redes
                .list()
                .iter()
                .filter(|(n, _)| !eh_virtual(n))
                .max_by_key(|(_, d)| d.total_received() + d.total_transmitted())
                .map(|(n, _)| RedeInfo { interface: n.clone(), velocidade_mbps: None, sem_fio: n.to_lowercase().contains("wi") }),
            None,
        );
        let sistema = match (System::name(), System::os_version()) {
            (Some(n), Some(v)) => format!("{n} {}", v.split_whitespace().next().unwrap_or(&v).split('.').next().unwrap_or(&v)),
            (Some(n), None) => n,
            _ => System::long_os_version().unwrap_or_default(),
        };
        Hardware {
            cpu: nome_curto_cpu(&self.nome_cpu),
            cpu_completo: self.nome_cpu.clone(),
            nucleos: self.nucleos,
            threads: self.sistema.cpus().len(),
            vram_bytes: gpu.as_ref().and_then(|g| g.vram_total_bytes),
            gpu: gpu.map(|g| g.nome),
            ram_bytes: self.sistema.total_memory(),
            discos,
            rede,
            placa_mae,
            sistema,
            kernel: System::kernel_version().unwrap_or_default(),
            host: System::host_name().unwrap_or_default(),
        }
    }

    /// Tempo ligado, em segundos.
    pub fn uptime() -> u64 {
        System::uptime()
    }

    #[cfg(not(target_os = "linux"))]
    fn discos_info(&self) -> Vec<DiscoInfo> {
        self.discos
            .list()
            .iter()
            .map(|d| DiscoInfo {
                dispositivo: d.mount_point().to_string_lossy().trim_end_matches('\\').to_string(),
                modelo: d.name().to_string_lossy().into_owned(),
                tamanho_bytes: d.total_space(),
                ssd: match d.kind() {
                    sysinfo::DiskKind::SSD => Some(true),
                    sysinfo::DiskKind::HDD => Some(false),
                    _ => None,
                },
            })
            .collect()
    }

    pub fn ler(&mut self) -> Leituras {
        let agora = Instant::now();
        let segundos = self.ultima.map(|t| agora.duration_since(t).as_secs_f64()).filter(|s| *s > 0.0);
        self.ultima = Some(agora);

        self.sistema.refresh_cpu_specifics(CpuRefreshKind::nothing().with_cpu_usage().with_frequency());
        self.sistema.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        self.redes.refresh(true);

        let cpus = self.sistema.cpus();
        let frequencia_mhz = if cpus.is_empty() { 0 } else { cpus.iter().map(|c| c.frequency()).sum::<u64>() / cpus.len() as u64 };
        #[cfg(target_os = "linux")]
        let (temperatura_c, sensor_temperatura) = match linux::temperatura_cpu() {
            Some((t, s)) => (Some(t), s),
            None => (None, String::new()),
        };
        #[cfg(not(target_os = "linux"))]
        let (temperatura_c, sensor_temperatura) = (None, String::new());

        let cpu = Cpu {
            nome: self.nome_cpu.clone(),
            nucleos: self.nucleos,
            threads: cpus.len(),
            uso: self.sistema.global_cpu_usage(),
            frequencia_mhz,
            temperatura_c,
            sensor_temperatura,
        };
        let memoria = Memoria { usada_bytes: self.sistema.used_memory(), total_bytes: self.sistema.total_memory() };

        let gpu = self.gpu_nvidia();
        #[cfg(target_os = "linux")]
        let gpu = gpu.or_else(linux::gpu_amd);

        Leituras { cpu, memoria, gpu, disco: self.disco(segundos), rede: self.rede(segundos) }
    }

    fn gpu_nvidia(&self) -> Option<Gpu> {
        let dispositivo = self.nvml.as_ref()?.device_by_index(0).ok()?;
        let memoria = dispositivo.memory_info().ok();
        Some(Gpu {
            nome: dispositivo.name().map(|n| n.replace("NVIDIA ", "").replace("GeForce ", "")).unwrap_or_else(|_| "GPU NVIDIA".into()),
            uso: dispositivo.utilization_rates().ok().map(|u| u.gpu as f32),
            temperatura_c: dispositivo
                .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
                .ok()
                .map(|t| t as f32),
            vram_usada_bytes: memoria.as_ref().map(|m| m.used),
            vram_total_bytes: memoria.as_ref().map(|m| m.total),
        })
    }

    #[cfg(target_os = "linux")]
    fn disco(&mut self, segundos: Option<f64>) -> Option<Disco> {
        self.linux.disco(segundos)
    }

    #[cfg(not(target_os = "linux"))]
    fn disco(&mut self, segundos: Option<f64>) -> Option<Disco> {
        self.discos.refresh(true);
        let segundos = segundos?;
        let (mut lidos, mut escritos) = (0u64, 0u64);
        for d in self.discos.list() {
            let u = d.usage();
            lidos += u.read_bytes;
            escritos += u.written_bytes;
        }
        Some(Disco { nome: "Discos".into(), leitura_bps: lidos as f64 / segundos, escrita_bps: escritos as f64 / segundos })
    }

    fn rede(&self, segundos: Option<f64>) -> Option<Rede> {
        #[cfg(target_os = "linux")]
        let padrao = linux::interface_padrao();
        #[cfg(not(target_os = "linux"))]
        let padrao: Option<String> = None;

        let lista = self.redes.list();
        // Interface da rota padrão; sem ela, a que mais trafegou desde o boot.
        let (nome, dados) = padrao.and_then(|n| lista.get_key_value(&n)).or_else(|| {
            lista
                .iter()
                .filter(|(n, _)| !eh_virtual(n))
                .max_by_key(|(_, d)| d.total_received() + d.total_transmitted())
        })?;
        let segundos = segundos?;
        Some(Rede {
            interface: nome.clone(),
            recebido_bps: dados.received() as f64 / segundos,
            enviado_bps: dados.transmitted() as f64 / segundos,
        })
    }
}

/// Loopback, VPNs e pontes de contêiner não representam o tráfego da máquina.
fn eh_virtual(nome: &str) -> bool {
    let n = nome.to_lowercase();
    ["lo", "loopback", "tailscale", "docker", "veth", "virbr", "br-", "tun", "wg", "zt", "incus", "lxc"]
        .iter()
        .any(|p| n == *p || n.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interfaces_virtuais() {
        for v in ["lo", "tailscale0", "docker0", "veth12ab", "virbr0", "wg0", "incusbr0"] {
            assert!(eh_virtual(v), "{v}");
        }
        for r in ["enp34s0", "eth0", "wlan0", "wlp3s0", "Ethernet", "Wi-Fi"] {
            assert!(!eh_virtual(r), "{r}");
        }
    }
}
