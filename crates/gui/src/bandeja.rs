//! Ícone na bandeja e comportamento de "segundo plano": fechar a janela não para o
//! monitoramento; o app sai pelo menu da bandeja ou pelo botão em Configurações.
//!
//! Sem bandeja disponível (ex.: GNOME sem a extensão AppIndicator), fechar só minimiza,
//! para o app nunca ficar invisível sem ter como abrir.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{CloseRequestResponse, ComponentHandle};

use crate::{AppWindow, Bandeja};

/// Há um lugar onde mostrar o ícone?
#[cfg(target_os = "linux")]
fn ha_bandeja() -> bool {
    use zbus::blocking::{fdo::DBusProxy, Connection};
    let Ok(nome) = "org.kde.StatusNotifierWatcher".try_into() else { return false };
    Connection::session()
        .and_then(|c| DBusProxy::new(&c))
        .ok()
        .and_then(|p| p.name_has_owner(nome).ok())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn ha_bandeja() -> bool {
    true
}

/// Traz a janela para a frente, esteja escondida, minimizada ou atrás de outras.
pub fn mostrar(ui: &AppWindow) {
    // Reabrir a superfície é o jeito portátil de ganhar o foco (inclusive no Wayland).
    let _ = ui.hide();
    ui.window().set_minimized(false);
    if let Err(e) = ui.show() {
        eprintln!("não foi possível abrir a janela: {e}");
    }
}

#[derive(Clone)]
pub struct Controle {
    icone: Rc<RefCell<Option<Bandeja>>>,
    ui: slint::Weak<AppWindow>,
}

impl Controle {
    /// Liga o botão de fechar e o "Sair"; o ícone é criado por [`Controle::atualizar`].
    pub fn new(ui: &AppWindow) -> Self {
        let c = Self { icone: Rc::default(), ui: ui.as_weak() };
        ui.window().on_close_requested({
            let c = c.clone();
            move || {
                let Some(ui) = c.ui.upgrade() else { return CloseRequestResponse::HideWindow };
                if !ui.get_segundo_plano() {
                    let _ = slint::quit_event_loop();
                    CloseRequestResponse::HideWindow
                } else if c.icone.borrow().is_some() && ha_bandeja() {
                    CloseRequestResponse::HideWindow
                } else {
                    ui.window().set_minimized(true);
                    CloseRequestResponse::KeepWindowShown
                }
            }
        });
        ui.on_sair(|| {
            let _ = slint::quit_event_loop();
        });
        c
    }

    pub fn ativa(&self) -> bool {
        self.icone.borrow().is_some()
    }

    /// Chamada a cada segundo: cria o ícone quando a bandeja existir (no login ela pode
    /// demorar) e mantém o menu e a dica em dia.
    pub fn atualizar(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.icone.borrow().is_none() && ha_bandeja() {
            match self.criar() {
                Ok(b) => *self.icone.borrow_mut() = Some(b),
                Err(e) => eprintln!("bandeja indisponível: {e}"),
            }
        }
        if let Some(b) = self.icone.borrow().as_ref() {
            b.set_travada(ui.get_pagina_travada());
            let estado = if ui.get_connected() {
                format!("open-turzx · {}", ui.get_display_pagina_nome())
            } else {
                "open-turzx · display desconectado".into()
            };
            b.set_estado(estado.into());
        }
    }

    fn criar(&self) -> Result<Bandeja, slint::PlatformError> {
        let b = Bandeja::new()?;
        let ui = self.ui.clone();
        b.on_abrir(move || {
            if let Some(ui) = ui.upgrade() {
                mostrar(&ui);
            }
        });
        let ui = self.ui.clone();
        b.on_proxima_pagina(move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_display_pagina_proxima();
            }
        });
        let ui = self.ui.clone();
        b.on_travar(move |travada| {
            if let Some(ui) = ui.upgrade() {
                ui.set_pagina_travada(travada);
                ui.invoke_config_display_mudou();
            }
        });
        b.on_sair(|| {
            let _ = slint::quit_event_loop();
        });
        b.show()?;
        Ok(b)
    }
}
