//! "Iniciar com o sistema".
//!
//! - Linux: `~/.config/autostart/dev.rafi.openturzx.desktop` (padrão XDG, vale para
//!   GNOME, KDE, XFCE...). No AppImage aponta para o próprio `.AppImage`; no Flatpak,
//!   para `flatpak run`.
//! - Windows: valor `open-turzx` em `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! - macOS: LaunchAgent em `~/Library/LaunchAgents/dev.rafi.openturzx.plist`.
//!
//! O app sempre sobe com `--minimizado` quando iniciado assim.

pub const ARG_MINIMIZADO: &str = "--minimizado";

/// Comando que abre esta instalação do app.
fn comando() -> std::io::Result<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(id) = std::env::var("FLATPAK_ID") {
            return Ok(format!("flatpak run {id} {ARG_MINIMIZADO}"));
        }
        // AppImage: o executável atual fica num ponto de montagem temporário.
        if let Some(appimage) = std::env::var_os("APPIMAGE") {
            return Ok(format!("{} {ARG_MINIMIZADO}", aspas(&appimage.to_string_lossy())));
        }
    }
    let exe = std::env::current_exe()?;
    Ok(format!("{} {ARG_MINIMIZADO}", aspas(&exe.to_string_lossy())))
}

fn aspas(caminho: &str) -> String {
    if caminho.contains(' ') {
        format!("\"{caminho}\"")
    } else {
        caminho.to_string()
    }
}

#[cfg(target_os = "linux")]
mod sistema {
    use std::path::PathBuf;

    fn arquivo() -> Option<PathBuf> {
        // No Flatpak, XDG_CONFIG_HOME aponta para dentro do sandbox; o autostart
        // precisa ir para o ~/.config de verdade.
        let base = if std::env::var_os("FLATPAK_ID").is_some() {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        };
        base.map(|b| b.join("autostart").join("dev.rafi.openturzx.desktop"))
    }

    pub fn ativo() -> bool {
        arquivo().is_some_and(|a| a.exists())
    }

    pub fn definir(ligar: bool, comando: &str) -> std::io::Result<()> {
        let Some(a) = arquivo() else { return Err(std::io::Error::other("pasta pessoal não encontrada")) };
        if !ligar {
            return match std::fs::remove_file(&a) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            };
        }
        std::fs::create_dir_all(a.parent().unwrap())?;
        std::fs::write(
            &a,
            format!(
                "[Desktop Entry]\nType=Application\nName=open-turzx\n\
                 Comment=Monitor de hardware no display TURZX\nExec={comando}\n\
                 Icon=dev.rafi.openturzx\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
            ),
        )
    }
}

#[cfg(windows)]
mod sistema {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    const CHAVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NOME: &str = "open-turzx";

    pub fn ativo() -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(CHAVE, KEY_READ)
            .and_then(|k| k.get_value::<String, _>(NOME))
            .is_ok()
    }

    pub fn definir(ligar: bool, comando: &str) -> std::io::Result<()> {
        let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(CHAVE, KEY_READ | KEY_WRITE)?;
        if ligar {
            k.set_value(NOME, &comando.to_string())
        } else {
            match k.delete_value(NOME) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod sistema {
    use std::path::PathBuf;

    fn arquivo() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/LaunchAgents/dev.rafi.openturzx.plist"))
    }

    pub fn ativo() -> bool {
        arquivo().is_some_and(|a| a.exists())
    }

    pub fn definir(ligar: bool, _comando: &str) -> std::io::Result<()> {
        let Some(a) = arquivo() else { return Err(std::io::Error::other("pasta pessoal não encontrada")) };
        if !ligar {
            return match std::fs::remove_file(&a) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            };
        }
        // LaunchAgent: o launchd abre o app no login (sem aspas: cada argumento é um <string>).
        let exe = std::env::current_exe()?;
        let xml = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        std::fs::create_dir_all(a.parent().unwrap())?;
        std::fs::write(
            &a,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict>\n\
                 <key>Label</key><string>dev.rafi.openturzx</string>\n\
                 <key>ProgramArguments</key><array><string>{}</string><string>{}</string></array>\n\
                 <key>RunAtLoad</key><true/>\n\
                 </dict></plist>\n",
                xml(&exe.to_string_lossy()),
                super::ARG_MINIMIZADO
            ),
        )
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod sistema {
    pub fn ativo() -> bool {
        false
    }
    pub fn definir(_: bool, _: &str) -> std::io::Result<()> {
        Err(std::io::Error::other("não suportado neste sistema"))
    }
}

pub fn ativo() -> bool {
    sistema::ativo()
}

pub fn definir(ligar: bool) -> std::io::Result<()> {
    sistema::definir(ligar, &comando()?)
}

/// Mantém o atalho apontando para o executável atual (ex.: AppImage movido ou
/// atualizado para outro nome).
pub fn atualizar_se_ativo() {
    if ativo() {
        let _ = definir(true);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn liga_e_desliga_no_autostart() {
        let dir = std::env::temp_dir().join(format!("open-turzx-autostart-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        std::env::remove_var("FLATPAK_ID");
        std::env::set_var("APPIMAGE", "/home/x/Apps/open turzx.AppImage");
        super::definir(true).unwrap();
        assert!(super::ativo());
        let texto = std::fs::read_to_string(dir.join("autostart/dev.rafi.openturzx.desktop")).unwrap();
        assert!(texto.contains("Exec=\"/home/x/Apps/open turzx.AppImage\" --minimizado"), "{texto}");
        super::definir(false).unwrap();
        assert!(!super::ativo());
        super::definir(false).unwrap(); // desligar de novo não é erro
        std::fs::remove_dir_all(dir).unwrap();
    }
}
