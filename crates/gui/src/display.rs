//! Ponte com o display físico: uma thread é dona da porta serial.
//!
//! A interface manda pedidos (quadro, brilho) por um canal. A thread junta o
//! que chegou enquanto estava ocupada e aplica só o estado mais recente, então
//! um envio lento nunca acumula fila. Se o display sair, ela volta a procurá-lo.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use open_turzx_core::Frame;
use open_turzx_display::{localizar, Display, Orientacao};
use slint::{ComponentHandle, Weak};

use crate::AppWindow;

pub enum Pedido {
    Quadro { quadro: Frame, orientacao: Orientacao },
    Brilho(u8),
}

/// Lado da interface. `desligada` não fala com hardware (capturas de tela).
pub struct Ponte(Option<Sender<Pedido>>);

impl Ponte {
    pub fn desligada() -> Self {
        Self(None)
    }

    pub fn enviar(&self, pedido: Pedido) {
        if let Some(tx) = &self.0 {
            let _ = tx.send(pedido);
        }
    }
}

pub fn iniciar(ui: &AppWindow, brilho: u8) -> Ponte {
    let (tx, rx) = mpsc::channel();
    let fraca = ui.as_weak();
    std::thread::Builder::new()
        .name("display".into())
        .spawn(move || trabalhar(rx, fraca, brilho))
        .expect("não foi possível iniciar a thread do display");
    Ponte(Some(tx))
}

/// O que a interface quer ver no display agora.
struct Desejado {
    brilho: u8,
    quadro: Option<(Frame, Orientacao)>,
}

fn status(ui: &Weak<AppWindow>, conectado: bool, rotulo: String) {
    let _ = ui.upgrade_in_event_loop(move |ui| {
        ui.set_connected(conectado);
        ui.set_device_label(rotulo.into());
    });
}

fn aviso(ui: &Weak<AppWindow>, texto: String) {
    let _ = ui.upgrade_in_event_loop(move |ui| ui.set_display_aviso(texto.into()));
}

fn trabalhar(rx: Receiver<Pedido>, ui: Weak<AppWindow>, brilho: u8) {
    let mut desejado = Desejado { brilho, quadro: None };
    loop {
        let caminho = loop {
            if let Some(c) = localizar() {
                break c;
            }
            if absorver(&rx, &mut desejado, Duration::from_secs(2)).is_err() {
                return;
            }
        };
        // Sem permissão na porta, abrir de novo a cada 2 s não adianta: avisa como resolver.
        if let Err(e) = std::fs::OpenOptions::new().read(true).write(true).open(&caminho) {
            let texto = match e.kind() {
                std::io::ErrorKind::PermissionDenied => Some(format!(
                    "Sem permissão para abrir {caminho}. Instale a regra udev do open-turzx (veja o README) ou entre no grupo dialout/uucp."
                )),
                std::io::ErrorKind::ResourceBusy => {
                    Some(format!("O display em {caminho} está sendo usado por outro programa. Feche o outro e ele conecta sozinho."))
                }
                _ => None,
            };
            if let Some(texto) = texto {
                aviso(&ui, texto);
                if absorver(&rx, &mut desejado, Duration::from_secs(2)).is_err() {
                    return;
                }
                continue;
            }
        }
        aviso(&ui, String::new());
        match sessao(&caminho, &rx, &mut desejado, &ui) {
            Ok(()) => return,
            Err(e) => {
                eprintln!("display: {e}");
                status(&ui, false, String::new());
                if absorver(&rx, &mut desejado, Duration::from_secs(2)).is_err() {
                    return;
                }
            }
        }
    }
}

/// Espera pedidos por até `espera` e aplica todos ao estado desejado.
/// `Err` quando a interface fechou.
fn absorver(rx: &Receiver<Pedido>, desejado: &mut Desejado, espera: Duration) -> Result<(), ()> {
    let primeiro = match rx.recv_timeout(espera) {
        Ok(p) => p,
        Err(RecvTimeoutError::Timeout) => return Ok(()),
        Err(RecvTimeoutError::Disconnected) => return Err(()),
    };
    for pedido in std::iter::once(primeiro).chain(rx.try_iter()) {
        match pedido {
            Pedido::Brilho(b) => desejado.brilho = b,
            Pedido::Quadro { quadro, orientacao } => desejado.quadro = Some((quadro, orientacao)),
        }
    }
    Ok(())
}

/// Uma conexão com o display. `Ok` = a interface fechou; `Err` = perdemos o display.
fn sessao(caminho: &str, rx: &Receiver<Pedido>, desejado: &mut Desejado, ui: &Weak<AppWindow>) -> Result<(), String> {
    let texto = |e: open_turzx_display::Erro| e.to_string();
    let mut display = Display::abrir_em(caminho).map_err(texto)?;
    display.ligar().map_err(texto)?;
    status(ui, true, format!("Turing 3,5 pol. · {caminho}"));

    // O estado do aparelho é desconhecido ao conectar: tudo é reenviado.
    let mut brilho_enviado = None;
    let mut orientacao_enviada = None;
    let mut ultimo: Option<Vec<u8>> = None;

    loop {
        if brilho_enviado != Some(desejado.brilho) {
            display.brilho(desejado.brilho).map_err(texto)?;
            brilho_enviado = Some(desejado.brilho);
        }
        if let Some((quadro, orientacao)) = desejado.quadro.take() {
            if orientacao_enviada != Some(orientacao) {
                display.definir_orientacao(orientacao).map_err(texto)?;
                orientacao_enviada = Some(orientacao);
                ultimo = None;
            }
            let (l, a) = display.tamanho();
            if (quadro.width, quadro.height) == (l as u32, a as u32) {
                let pixels = quadro.to_rgb565_le();
                let inicio = std::time::Instant::now();
                let bytes = display.atualizar(ultimo.as_deref(), &pixels).map_err(texto)?;
                if std::env::var_os("OPEN_TURZX_DEBUG").is_some() {
                    eprintln!("display: {} KB em {} ms", bytes / 1024, inicio.elapsed().as_millis());
                }
                ultimo = Some(pixels);
            }
        }
        if absorver(rx, desejado, Duration::from_secs(5)).is_err() {
            return Ok(());
        }
        if !std::path::Path::new(caminho).exists() {
            return Err("display desconectado".into());
        }
    }
}
