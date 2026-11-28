//! Bateria dos periféricos sem fio (mouse, teclado, headset, controle...).
//! Portado do AI Notch. Cada sistema tem a sua fonte:
//! - Linux: UPower via D-Bus. O kernel já lê Logitech (Unifying/Bolt/Lightspeed),
//!   DualSense/DualShock, Xbox e qualquer Bluetooth com bateria (BlueZ).
//! - Windows: carga Bluetooth que o sistema mantém (SetupAPI) e controles Xbox.
//!
//! A bateria do notebook fica de fora: aqui são só periféricos.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;

/// A ordem da declaração é a ordem de exibição (headset primeiro).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tipo {
    Headset,
    Fones,
    Mouse,
    Teclado,
    Controle,
    Caneta,
    Outro,
}

impl Tipo {
    pub fn rotulo(self) -> &'static str {
        match self {
            Tipo::Headset => "Headset",
            Tipo::Fones => "Fones",
            Tipo::Mouse => "Mouse",
            Tipo::Teclado => "Teclado",
            Tipo::Controle => "Controle",
            Tipo::Caneta => "Caneta",
            Tipo::Outro => "Dispositivo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    Descarregando,
    Carregando,
    Cheia,
    Desconhecido,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conexao {
    Bluetooth,
    /// Receptor USB do fabricante (ex.: Logitech Unifying/Bolt/Lightspeed).
    /// Por enquanto só o Linux identifica (pelo driver hid-logitech-hidpp).
    Receptor,
    /// Cabo USB.
    Usb,
    Desconhecida,
}

impl Conexao {
    pub fn rotulo(self) -> &'static str {
        match self {
            Conexao::Bluetooth => "Bluetooth",
            Conexao::Receptor => "Receptor USB",
            Conexao::Usb => "USB",
            Conexao::Desconhecida => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dispositivo {
    /// Identidade estável entre leituras (no Linux, o native-path do UPower).
    pub id: String,
    pub nome: String,
    pub tipo: Tipo,
    /// `None`: o dispositivo está ligado, mas não informa a bateria.
    pub percentual: Option<u8>,
    pub estado: Estado,
    pub conexao: Conexao,
}

/// Roda para sempre numa thread própria e chama `aviso` só quando a lista muda.
/// Em sistemas sem suporte, retorna imediatamente.
pub fn observar(mut aviso: impl FnMut(Vec<Dispositivo>)) {
    let mut anterior: Option<Vec<Dispositivo>> = None;
    let mut entregar = move |mut lista: Vec<Dispositivo>| {
        lista.sort_by(|a, b| a.tipo.cmp(&b.tipo).then_with(|| a.nome.cmp(&b.nome)));
        if anterior.as_ref() != Some(&lista) {
            anterior = Some(lista.clone());
            aviso(lista);
        }
    };
    #[cfg(target_os = "linux")]
    linux::observar(&mut entregar);
    #[cfg(windows)]
    win::observar(&mut entregar);
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = &mut entregar;
}

/// Uma leitura avulsa (diagnóstico e testes manuais).
pub fn ler_agora() -> Result<Vec<Dispositivo>, String> {
    #[cfg(target_os = "linux")]
    return linux::ler_agora();
    #[cfg(windows)]
    return Ok(win::ler_agora());
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Leitura de periféricos ainda não suportada neste sistema.".into())
}

/// Palpite do tipo pelo nome, para sistemas que não informam (Windows).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn tipo_pelo_nome(nome: &str) -> Tipo {
    let n = nome.to_lowercase();
    let tem = |palavras: &[&str]| palavras.iter().any(|p| n.contains(p));
    if tem(&["headset", "arctis", "cloud", "blackshark", "barracuda"]) {
        Tipo::Headset
    } else if tem(&["buds", "airpods", "headphone", "fone", "wh-", "wf-", "beats", "earbud"]) {
        Tipo::Fones
    } else if tem(&["mouse", "mx master", "mx anywhere", "trackball"]) {
        Tipo::Mouse
    } else if tem(&["keyboard", "teclado", "keys", "k380", "k780"]) {
        Tipo::Teclado
    } else if tem(&["controller", "controle", "gamepad", "dualsense", "dualshock", "xbox", "8bitdo"]) {
        Tipo::Controle
    } else if tem(&["pen", "caneta", "stylus"]) {
        Tipo::Caneta
    } else {
        Tipo::Outro
    }
}

/// Propriedades relevantes de um `org.freedesktop.UPower.Device`, já extraídas do D-Bus.
#[derive(Debug, Default)]
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) struct PropriedadesUpower {
    pub tipo: Option<u32>,
    pub fonte_de_energia: bool,
    pub presente: bool,
    pub caminho_nativo: String,
    pub modelo: String,
    pub fabricante: String,
    pub estado: u32,
    pub percentual: f64,
}

/// Traduz um dispositivo do UPower; `None` para o que não é periférico.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn de_upower(p: PropriedadesUpower) -> Option<Dispositivo> {
    let tipo_upower = p.tipo?;
    // Bateria do notebook (fonte de energia do sistema), tipo desconhecido,
    // carregador, nobreak e monitor ficam de fora.
    if p.fonte_de_energia || !p.presente || matches!(tipo_upower, 0 | 1 | 3 | 4) {
        return None;
    }
    let tipo = match tipo_upower {
        5 => Tipo::Mouse,
        6 => Tipo::Teclado,
        12 => Tipo::Controle,
        13 => Tipo::Caneta,
        17 => Tipo::Headset,
        19 => Tipo::Fones,
        _ => Tipo::Outro,
    };
    let limpo = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    let nome = limpo(&p.modelo).or_else(|| limpo(&p.fabricante)).unwrap_or_else(|| tipo.rotulo().to_string());
    let conexao = if p.caminho_nativo.starts_with("/org/bluez") {
        Conexao::Bluetooth
    } else if p.caminho_nativo.contains("hidpp_battery") {
        Conexao::Receptor
    } else {
        Conexao::Desconhecida
    };
    let estado = match p.estado {
        1 => Estado::Carregando,
        4 => Estado::Cheia,
        2 | 3 | 6 => Estado::Descarregando,
        _ => Estado::Desconhecido,
    };
    let percentual = Some(p.percentual.round().clamp(0.0, 100.0) as u8);
    Some(Dispositivo { id: p.caminho_nativo, nome, tipo, percentual, estado, conexao })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tipo_pelo_nome_cobre_nomes_comuns() {
        assert_eq!(tipo_pelo_nome("Logitech MX Master 3S"), Tipo::Mouse);
        assert_eq!(tipo_pelo_nome("Pebble K380s"), Tipo::Teclado);
        assert_eq!(tipo_pelo_nome("Galaxy Buds2 Pro"), Tipo::Fones);
        assert_eq!(tipo_pelo_nome("Xbox Wireless Controller"), Tipo::Controle);
        assert_eq!(tipo_pelo_nome("HyperX Cloud III"), Tipo::Headset);
        assert_eq!(tipo_pelo_nome("Alto-falante JBL"), Tipo::Outro);
    }

    #[test]
    fn upower_mouse_logitech_por_receptor() {
        let d = de_upower(PropriedadesUpower {
            tipo: Some(5),
            presente: true,
            caminho_nativo: "hidpp_battery_0".into(),
            modelo: " MX Master 3S ".into(),
            estado: 2,
            percentual: 81.6,
            ..Default::default()
        })
        .unwrap();
        assert_eq!((d.nome.as_str(), d.tipo, d.percentual), ("MX Master 3S", Tipo::Mouse, Some(82)));
        assert_eq!((d.conexao, d.estado), (Conexao::Receptor, Estado::Descarregando));
    }

    #[test]
    fn upower_descarta_o_que_nao_e_periferico() {
        let base = || PropriedadesUpower { tipo: Some(2), presente: true, ..Default::default() };
        assert!(de_upower(PropriedadesUpower { fonte_de_energia: true, ..base() }).is_none(), "bateria do notebook");
        assert!(de_upower(PropriedadesUpower { tipo: Some(1), ..base() }).is_none(), "carregador");
        assert!(de_upower(PropriedadesUpower { presente: false, ..base() }).is_none(), "ausente");
        assert!(de_upower(PropriedadesUpower { tipo: None, ..base() }).is_none(), "sem tipo");
    }

    #[test]
    fn upower_headset_bluetooth_sem_nome_usa_o_tipo() {
        let d = de_upower(PropriedadesUpower {
            tipo: Some(17),
            presente: true,
            caminho_nativo: "/org/bluez/hci0/dev_AA".into(),
            estado: 1,
            percentual: 40.0,
            ..Default::default()
        })
        .unwrap();
        assert_eq!((d.nome.as_str(), d.conexao, d.estado), ("Headset", Conexao::Bluetooth, Estado::Carregando));
    }
}
