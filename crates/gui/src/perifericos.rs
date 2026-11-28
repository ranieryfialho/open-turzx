//! Bateria dos periféricos: uma thread observa o sistema e a interface só
//! recebe a lista quando ela muda.

use std::cell::RefCell;

use open_turzx_peripherals::{observar, Dispositivo, Estado, Tipo};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, Periferico};

/// Ícones de traço em viewbox 24 × 24.
fn icone(tipo: Tipo) -> &'static str {
    match tipo {
        Tipo::Headset => "M4 15 V12 A8 8 0 0 1 20 12 V15 M4 14 H7 V20 H4 Z M17 14 H20 V20 H17 Z",
        Tipo::Fones => "M7 5 A3 3 0 0 1 10 8 V15 A2 2 0 0 1 6 15 V8 M17 5 A3 3 0 0 0 14 8 V15 A2 2 0 0 0 18 15 V8",
        Tipo::Mouse => "M12 3 C8.5 3 6.5 5.5 6.5 9 V15 C6.5 18.5 8.5 21 12 21 C15.5 21 17.5 18.5 17.5 15 V9 C17.5 5.5 15.5 3 12 3 Z M12 7 V10",
        Tipo::Teclado => "M3 7 H21 V17 H3 Z M6.5 10.5 H7.5 M10.5 10.5 H11.5 M14.5 10.5 H15.5 M17 10.5 H17.5 M7.5 14 H16.5",
        Tipo::Controle => "M7 8 H17 C20 8 22 12 22 15 C22 18 20 19 18 17 L16 15 H8 L6 17 C4 19 2 18 2 15 C2 12 4 8 7 8 Z M7 10.5 V13.5 M5.5 12 H8.5 M16 11.5 H16.5 M18 13 H18.5",
        Tipo::Caneta => "M4 20 L8 19 L19 8 L16 5 L5 16 Z M14 7 L17 10",
        Tipo::Outro => "M3 8 H18 V16 H3 Z M20 11 V13",
    }
}

thread_local! {
    static ULTIMA: RefCell<Vec<Dispositivo>> = const { RefCell::new(Vec::new()) };
}

fn detalhe(d: &Dispositivo) -> String {
    let estado = match d.estado {
        Estado::Carregando => "carregando",
        Estado::Cheia => "carga completa",
        Estado::Descarregando | Estado::Desconhecido => "",
    };
    [d.tipo.rotulo(), d.conexao.rotulo(), estado].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// Periféricos no formato da página do display.
pub fn para_display() -> Vec<open_turzx_core::Periferico> {
    ULTIMA.with_borrow(|lista| {
        lista
            .iter()
            .map(|d| open_turzx_core::Periferico {
                nome: d.nome.clone(),
                // O raio na bateria já indica a carga; o texto fica só com tipo e conexão.
                detalhe: [d.tipo.rotulo(), d.conexao.rotulo()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                percentual: d.percentual,
                carregando: d.estado == Estado::Carregando,
            })
            .collect()
    })
}

fn converter(d: &Dispositivo) -> Periferico {
    let detalhe = detalhe(d);
    Periferico {
        id: d.id.as_str().into(),
        nome: d.nome.as_str().into(),
        detalhe: detalhe.into(),
        icone: icone(d.tipo).into(),
        // -1: ligado, sem informação de bateria.
        pct: d.percentual.map_or(-1, i32::from),
        carregando: d.estado == Estado::Carregando,
    }
}

fn mostrar(ui: &AppWindow, lista: &[Dispositivo]) {
    ULTIMA.with_borrow_mut(|u| *u = lista.to_vec());
    ui.set_perifericos(ModelRc::new(VecModel::from(lista.iter().map(converter).collect::<Vec<_>>())));
}

/// Inicia a observação. Em `demo`, mostra periféricos fictícios.
pub fn conectar(ui: &AppWindow, demo: bool) {
    if demo {
        return mostrar(ui, &demo_lista());
    }
    let fraca = ui.as_weak();
    std::thread::Builder::new()
        .name("perifericos".into())
        .spawn(move || {
            observar(|lista| {
                let _ = fraca.upgrade_in_event_loop(move |ui| mostrar(&ui, &lista));
            })
        })
        .expect("não foi possível iniciar a thread de periféricos");
}

fn demo_lista() -> Vec<Dispositivo> {
    use open_turzx_peripherals::Conexao;
    let d = |id: &str, nome: &str, tipo, percentual, estado, conexao| Dispositivo {
        id: id.into(),
        nome: nome.into(),
        tipo,
        percentual,
        estado,
        conexao,
    };
    vec![
        d("h", "Arctis Nova 7", Tipo::Headset, Some(64), Estado::Descarregando, Conexao::Receptor),
        d("m", "MX Master 3S", Tipo::Mouse, Some(23), Estado::Descarregando, Conexao::Receptor),
        d("t", "MX Keys Mini", Tipo::Teclado, Some(88), Estado::Carregando, Conexao::Bluetooth),
        d("c", "DualSense", Tipo::Controle, Some(12), Estado::Descarregando, Conexao::Bluetooth),
        d("j", "8BitDo Ultimate 2", Tipo::Controle, None, Estado::Desconhecido, Conexao::Receptor),
    ]
}
