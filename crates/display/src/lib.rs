//! Protocolo "rev A" dos displays TURZX / Turing Smart Screen 3,5" (USB `1a86:5722`).
//!
//! Levantado por análise estática do `usbmonitor.exe` original (REA) e
//! compatível com a documentação pública do protocolo rev A:
//! - Porta serial 115200 8N1, DTR e RTS ligados.
//! - Cada comando é um pacote de 6 bytes: x, y, ex, ey (10 bits cada)
//!   empacotados nos 5 primeiros bytes e o código do comando no 6º.
//! - Imagens: comando 197 com o retângulo, seguido dos pixels em RGB565 LE.
//!
//! O firmware tem outros comandos (130, 131, 162, 164, 180, 195, 201, 212),
//! aparentemente ligados à memória flash interna. Eles não são usados aqui.

use std::io::Write;
use std::time::Duration;

pub mod protocolo;

pub use protocolo::Orientacao;

pub const VID: u16 = 0x1a86;
pub const PID: u16 = 0x5722;
pub const LARGURA: u16 = 320;
pub const ALTURA: u16 = 480;

/// Tamanho dos blocos de escrita. O app original usa 64 por padrão (`code.ini`),
/// com 0 ou 8192 como alternativa se o display travar na inicialização.
const BLOCO_PADRAO: usize = 4096;

#[derive(Debug)]
pub enum Erro {
    NaoEncontrado,
    Porta(serialport::Error),
    Escrita(std::io::Error),
    Retangulo(String),
}

impl std::fmt::Display for Erro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Erro::NaoEncontrado => write!(f, "display não encontrado (USB {VID:04x}:{PID:04x})"),
            Erro::Porta(e) => write!(f, "não foi possível abrir a porta serial: {e}"),
            Erro::Escrita(e) => write!(f, "falha ao escrever no display: {e}"),
            Erro::Retangulo(e) => write!(f, "retângulo inválido: {e}"),
        }
    }
}

impl std::error::Error for Erro {}

impl From<std::io::Error> for Erro {
    fn from(e: std::io::Error) -> Self {
        Erro::Escrita(e)
    }
}

/// Procura a porta serial do display pelo VID/PID.
pub fn localizar() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        localizar_sysfs()
    }
    #[cfg(not(target_os = "linux"))]
    {
        serialport::available_ports().ok()?.into_iter().find_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(info) if info.vid == VID && info.pid == PID => Some(p.port_name),
            _ => None,
        })
    }
}

/// `/sys/class/tty/ttyACM*/device` aponta para a interface USB; o dispositivo
/// (com `idVendor`/`idProduct`) é o diretório pai.
#[cfg(target_os = "linux")]
fn localizar_sysfs() -> Option<String> {
    let mut nomes: Vec<String> = std::fs::read_dir("/sys/class/tty")
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("ttyACM"))
        .collect();
    nomes.sort();
    nomes.into_iter().find_map(|nome| {
        let usb = std::path::Path::new("/sys/class/tty").join(&nome).join("device/..");
        let ler = |arquivo: &str| {
            std::fs::read_to_string(usb.join(arquivo)).ok().and_then(|s| u16::from_str_radix(s.trim(), 16).ok())
        };
        (ler("idVendor") == Some(VID) && ler("idProduct") == Some(PID)).then(|| format!("/dev/{nome}"))
    })
}

pub struct Display {
    porta: Box<dyn serialport::SerialPort>,
    orientacao: Orientacao,
    bloco: usize,
}

impl Display {
    /// Localiza e abre o display.
    pub fn abrir() -> Result<Self, Erro> {
        let caminho = localizar().ok_or(Erro::NaoEncontrado)?;
        Self::abrir_em(&caminho)
    }

    pub fn abrir_em(caminho: &str) -> Result<Self, Erro> {
        let mut porta = serialport::new(caminho, 115_200)
            .data_bits(serialport::DataBits::Eight)
            .stop_bits(serialport::StopBits::One)
            .parity(serialport::Parity::None)
            .flow_control(serialport::FlowControl::None)
            .timeout(Duration::from_secs(1))
            .open()
            .map_err(Erro::Porta)?;
        porta.write_data_terminal_ready(true).map_err(Erro::Porta)?;
        porta.write_request_to_send(true).map_err(Erro::Porta)?;
        Ok(Self { porta, orientacao: Orientacao::Retrato, bloco: BLOCO_PADRAO })
    }

    pub fn orientacao(&self) -> Orientacao {
        self.orientacao
    }

    /// Largura e altura visíveis na orientação atual.
    pub fn tamanho(&self) -> (u16, u16) {
        self.orientacao.tamanho()
    }

    fn enviar(&mut self, bytes: &[u8]) -> Result<(), Erro> {
        for parte in bytes.chunks(self.bloco.max(1)) {
            self.porta.write_all(parte)?;
        }
        self.porta.flush()?;
        Ok(())
    }

    pub fn ligar(&mut self) -> Result<(), Erro> {
        self.enviar(&protocolo::ligar())
    }

    pub fn desligar(&mut self) -> Result<(), Erro> {
        self.enviar(&protocolo::desligar())
    }

    /// Brilho em porcentagem (0–100). O protocolo usa 0 = máximo e 255 = apagado.
    pub fn brilho(&mut self, porcentagem: u8) -> Result<(), Erro> {
        self.enviar(&protocolo::brilho(porcentagem))
    }

    pub fn definir_orientacao(&mut self, orientacao: Orientacao) -> Result<(), Erro> {
        self.enviar(&protocolo::orientacao(orientacao))?;
        self.orientacao = orientacao;
        Ok(())
    }

    /// Desenha uma imagem RGB565 little-endian no retângulo (x, y, largura, altura).
    pub fn desenhar(&mut self, x: u16, y: u16, largura: u16, altura: u16, rgb565: &[u8]) -> Result<(), Erro> {
        let (lv, av) = self.tamanho();
        if largura == 0 || altura == 0 || x + largura > lv || y + altura > av {
            return Err(Erro::Retangulo(format!("{largura}×{altura} em ({x},{y}) não cabe em {lv}×{av}")));
        }
        let esperado = largura as usize * altura as usize * 2;
        if rgb565.len() != esperado {
            return Err(Erro::Retangulo(format!("{} bytes de pixels, esperado {esperado}", rgb565.len())));
        }
        self.enviar(&protocolo::cabecalho_imagem(x, y, largura, altura))?;
        self.enviar(rgb565)
    }

    /// Desenha a tela inteira na orientação atual.
    pub fn desenhar_tela(&mut self, rgb565: &[u8]) -> Result<(), Erro> {
        let (l, a) = self.tamanho();
        self.desenhar(0, 0, l, a, rgb565)
    }

    /// Envia só os blocos que mudaram em relação a `anterior` (tela inteira, mesma
    /// orientação). Sem `anterior`, envia tudo. Devolve quantos bytes de pixel foram enviados.
    pub fn atualizar(&mut self, anterior: Option<&[u8]>, atual: &[u8]) -> Result<usize, Erro> {
        let (l, a) = self.tamanho();
        let Some(anterior) = anterior.filter(|p| p.len() == atual.len()) else {
            self.desenhar_tela(atual)?;
            return Ok(atual.len());
        };
        let mut enviados = 0;
        for r in protocolo::retangulos_alterados(anterior, atual, l, a, BLOCO_DIFERENCA) {
            let pixels = protocolo::recortar(atual, l, r);
            enviados += pixels.len();
            self.desenhar(r.x, r.y, r.largura, r.altura, &pixels)?;
        }
        Ok(enviados)
    }
}

/// Lado dos blocos comparados na atualização parcial (divide 320 e 480).
const BLOCO_DIFERENCA: u16 = 40;
