//! Periféricos pelo UPower (D-Bus do sistema), mais os controles que o kernel
//! reconhece como joystick mas que não informam bateria (ex.: 8BitDo no modo Xbox
//! pelo receptor 2,4 GHz). Esses aparecem como "ligado", sem porcentagem.
//!
//! O AI Notch assina os sinais do UPower; aqui uma releitura periódica basta:
//! a chamada é local e barata. O intervalo curto é para o controle aparecer e
//! sumir logo quando é ligado ou desligado.

use std::collections::HashMap;
use std::time::Duration;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use std::path::Path;

use crate::{de_upower, Conexao, Dispositivo, Estado, PropriedadesUpower, Tipo};

const UPOWER: &str = "org.freedesktop.UPower";
const CAMINHO_UPOWER: &str = "/org/freedesktop/UPower";
const INTERFACE_DISPOSITIVO: &str = "org.freedesktop.UPower.Device";
const INTERVALO: Duration = Duration::from_secs(10);

/// Roda para sempre; se o D-Bus/UPower cair, tenta reconectar.
pub fn observar(aviso: &mut impl FnMut(Vec<Dispositivo>)) {
    loop {
        match Connection::system() {
            Ok(conexao) => loop {
                match listar(&conexao) {
                    Ok(lista) => aviso(lista),
                    Err(e) => {
                        eprintln!("periféricos: falha ao ler o UPower ({e}); reconectando");
                        break;
                    }
                }
                std::thread::sleep(INTERVALO);
            },
            Err(e) => eprintln!("periféricos: D-Bus do sistema indisponível ({e})"),
        }
        std::thread::sleep(INTERVALO);
    }
}

pub fn ler_agora() -> Result<Vec<Dispositivo>, String> {
    let conexao = Connection::system().map_err(|e| format!("D-Bus do sistema indisponível: {e}"))?;
    listar(&conexao).map_err(|e| format!("Falha ao ler o UPower: {e}"))
}

fn listar(conexao: &Connection) -> zbus::Result<Vec<Dispositivo>> {
    let upower = Proxy::new(conexao, UPOWER, CAMINHO_UPOWER, UPOWER)?;
    let caminhos: Vec<OwnedObjectPath> = upower.call("EnumerateDevices", &())?;
    let mut lista = Vec::new();
    for caminho in caminhos {
        let propriedades = Proxy::new(conexao, UPOWER, caminho, "org.freedesktop.DBus.Properties")?;
        let Ok(mapa) = propriedades.call::<_, _, HashMap<String, OwnedValue>>("GetAll", &(INTERFACE_DISPOSITIVO,)) else {
            continue;
        };
        if let Some(d) = de_upower(extrair(&mapa)) {
            lista.push(d);
        }
    }
    lista.extend(controles_sem_bateria(Path::new("/sys/class/input")));
    Ok(lista)
}

/// Joysticks (`/sys/class/input/js*`) cujo dispositivo HID não tem `power_supply`:
/// os que têm já vêm do UPower, com bateria.
fn controles_sem_bateria(input: &Path) -> Vec<Dispositivo> {
    let Ok(entradas) = std::fs::read_dir(input) else { return Vec::new() };
    let mut lista: Vec<Dispositivo> = entradas
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("js"))
        .filter_map(|e| {
            // jsN/device → inputN; o pai dele é o dispositivo HID/USB.
            let dispositivo = std::fs::canonicalize(e.path().join("device")).ok()?;
            let pai = dispositivo.parent()?;
            if pai.join("power_supply").is_dir() {
                return None;
            }
            let nome = std::fs::read_to_string(dispositivo.join("name")).ok()?.trim().to_string();
            let caminho = dispositivo.to_string_lossy();
            let conexao = if caminho.contains("bluetooth") {
                Conexao::Bluetooth
            } else if nome.to_lowercase().contains("wireless") {
                Conexao::Receptor
            } else if caminho.contains("/usb") {
                Conexao::Usb
            } else {
                Conexao::Desconhecida
            };
            Some(Dispositivo {
                id: format!("joystick:{}", pai.file_name()?.to_string_lossy()),
                nome: limpar_nome_controle(&nome),
                tipo: Tipo::Controle,
                percentual: None,
                estado: Estado::Desconhecido,
                conexao,
            })
        })
        .collect();
    lista.sort_by(|a, b| a.id.cmp(&b.id));
    lista
}

/// "8BitDo Ultimate 2 Wireless Controller" → "8BitDo Ultimate 2".
fn limpar_nome_controle(nome: &str) -> String {
    let mut s = nome.trim().to_string();
    for sufixo in [" for PC", " Controller", " Wireless", " Gamepad"] {
        if let Some(i) = s.rfind(sufixo) {
            if i + sufixo.len() == s.len() {
                s.truncate(i);
            }
        }
    }
    if s.is_empty() { nome.trim().to_string() } else { s }
}

fn extrair(mapa: &HashMap<String, OwnedValue>) -> PropriedadesUpower {
    let valor = |chave: &str| mapa.get(chave);
    let numero = |chave: &str| valor(chave).and_then(|v| v.downcast_ref::<u32>().ok());
    let logico = |chave: &str| valor(chave).and_then(|v| v.downcast_ref::<bool>().ok());
    let texto = |chave: &str| valor(chave).and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_string)).unwrap_or_default();
    PropriedadesUpower {
        tipo: numero("Type"),
        fonte_de_energia: logico("PowerSupply").unwrap_or(false),
        presente: logico("IsPresent").unwrap_or(true),
        caminho_nativo: texto("NativePath"),
        modelo: texto("Model"),
        fabricante: texto("Vendor"),
        estado: numero("State").unwrap_or(0),
        percentual: valor("Percentage").and_then(|v| v.downcast_ref::<f64>().ok()).unwrap_or(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_de_controle() {
        assert_eq!(limpar_nome_controle("8BitDo Ultimate 2 Wireless Controller"), "8BitDo Ultimate 2");
        assert_eq!(limpar_nome_controle("8BitDo Ultimate 2 Wireless Controller for PC"), "8BitDo Ultimate 2");
        assert_eq!(limpar_nome_controle("Xbox Wireless Controller"), "Xbox");
        assert_eq!(limpar_nome_controle("Controller"), "Controller");
    }

    #[test]
    fn joystick_sem_bateria() {
        // Imita o sysfs: input/js0 → devices/hid/input5, sem power_supply no hid;
        // input/js1 → devices/hid2/input6, com power_supply (fica para o UPower).
        let raiz = std::env::temp_dir().join(format!("open-turzx-js-{}", std::process::id()));
        let input = raiz.join("class/input");
        std::fs::create_dir_all(&input).unwrap();
        for (js, hid, nome, bateria) in [("js0", "usb5/hid", "8BitDo Ultimate 2 Wireless Controller", false), ("js1", "bluetooth/hid2", "DualSense", true)] {
            let dev = raiz.join("devices").join(hid).join("input");
            std::fs::create_dir_all(&dev).unwrap();
            std::fs::write(dev.join("name"), format!("{nome}\n")).unwrap();
            if bateria {
                std::fs::create_dir_all(raiz.join("devices").join(hid).join("power_supply")).unwrap();
            }
            std::fs::create_dir_all(input.join(js)).unwrap();
            std::os::unix::fs::symlink(&dev, input.join(js).join("device")).unwrap();
        }
        let lista = controles_sem_bateria(&input);
        std::fs::remove_dir_all(&raiz).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].nome, "8BitDo Ultimate 2");
        assert_eq!(lista[0].percentual, None);
        assert_eq!(lista[0].conexao, Conexao::Receptor);
    }
}
