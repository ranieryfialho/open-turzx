//! Tokens das IAs ficam no cofre do sistema (Gerenciador de Credenciais no
//! Windows, Keychain no macOS, Secret Service/KWallet/GNOME Keyring no Linux).
//! Sistemas sem cofre caem num arquivo local com permissão 0600.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::Armazem;

const SERVICO: &str = "dev.rafi.openturzx";

fn arquivo_reserva(armazem: &Armazem) -> Result<PathBuf, String> {
    let dir = armazem.dir_dados();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    Ok(dir.join("tokens.json"))
}

fn ler_reserva(armazem: &Armazem) -> BTreeMap<String, String> {
    arquivo_reserva(armazem)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn gravar_reserva(armazem: &Armazem, mapa: &BTreeMap<String, String>) -> Result<(), String> {
    let caminho = arquivo_reserva(armazem)?;
    let texto = serde_json::to_string(mapa).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        // Cria já com 0600, para o token nunca existir com permissão aberta.
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut arquivo = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&caminho)
            .map_err(|e| e.to_string())?;
        // `mode` só vale na criação; corrige um arquivo antigo que esteja aberto demais.
        use std::os::unix::fs::PermissionsExt;
        let _ = arquivo.set_permissions(std::fs::Permissions::from_mode(0o600));
        arquivo.write_all(texto.as_bytes()).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&caminho, texto).map_err(|e| e.to_string())
    }
}

pub fn salvar(armazem: &Armazem, id: &str, token: &str) -> Result<(), String> {
    let no_cofre = keyring::Entry::new(SERVICO, id).and_then(|e| e.set_password(token));
    let mut reserva = ler_reserva(armazem);
    match no_cofre {
        Ok(()) => {
            // Se a conta já esteve no arquivo, não deixa a cópia velha lá.
            if reserva.remove(id).is_some() {
                gravar_reserva(armazem, &reserva)?;
            }
        }
        Err(_) => {
            reserva.insert(id.into(), token.into());
            gravar_reserva(armazem, &reserva)?;
        }
    }
    Ok(())
}

pub fn ler(armazem: &Armazem, id: &str) -> Result<String, String> {
    if let Ok(token) = keyring::Entry::new(SERVICO, id).and_then(|e| e.get_password()) {
        return Ok(token);
    }
    ler_reserva(armazem)
        .remove(id)
        .ok_or_else(|| "Token desta conta não encontrado — conecte a conta de novo.".into())
}

pub fn remover(armazem: &Armazem, id: &str) -> Result<(), String> {
    if let Ok(entrada) = keyring::Entry::new(SERVICO, id) {
        let _ = entrada.delete_credential();
    }
    let mut reserva = ler_reserva(armazem);
    if reserva.remove(id).is_some() {
        gravar_reserva(armazem, &reserva)?;
    }
    Ok(())
}
