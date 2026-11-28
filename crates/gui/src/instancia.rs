//! Uma janela só: abrir o app de novo traz a janela que já está aberta para a frente
//! (duas instâncias brigariam pela porta serial do display).
//!
//! Linux: socket Unix em `$XDG_RUNTIME_DIR/open-turzx/instancia.sock`.
//! Windows: TCP em 127.0.0.1 numa porta fixa.

use std::io::{BufRead, BufReader, Write};

const MENSAGEM: &str = "mostrar";

#[cfg(unix)]
mod meio {
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;

    pub type Ouvinte = UnixListener;
    pub type Conexao = UnixStream;

    fn caminho() -> PathBuf {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("open-turzx")
            .join("instancia.sock")
    }

    pub fn conectar() -> Option<Conexao> {
        UnixStream::connect(caminho()).ok()
    }

    pub fn ouvir() -> std::io::Result<Ouvinte> {
        let c = caminho();
        if let Some(p) = c.parent() {
            std::fs::create_dir_all(p)?;
        }
        // Ninguém atendeu em conectar(): o arquivo é de uma instância que caiu.
        let _ = std::fs::remove_file(&c);
        UnixListener::bind(c)
    }
}

#[cfg(not(unix))]
mod meio {
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::time::Duration;

    pub type Ouvinte = TcpListener;
    pub type Conexao = TcpStream;
    const ENDERECO: (Ipv4Addr, u16) = (Ipv4Addr::LOCALHOST, 47_321);

    pub fn conectar() -> Option<Conexao> {
        TcpStream::connect_timeout(&SocketAddr::from(ENDERECO), Duration::from_millis(300)).ok()
    }

    pub fn ouvir() -> std::io::Result<Ouvinte> {
        TcpListener::bind(ENDERECO)
    }
}

/// `true` se este processo é a primeira instância (e passa a atender as próximas,
/// chamando `mostrar` a cada pedido). `false` se já havia uma: ela foi avisada.
pub fn reivindicar(mostrar: impl Fn() + Send + 'static) -> bool {
    if let Some(mut c) = meio::conectar() {
        let _ = writeln!(c, "{MENSAGEM}");
        return false;
    }
    match meio::ouvir() {
        Ok(ouvinte) => {
            let _ = std::thread::Builder::new().name("instancia".into()).spawn(move || {
                for c in ouvinte.incoming().flatten() {
                    let mut linha = String::new();
                    if BufReader::new(c).read_line(&mut linha).is_ok() && linha.trim() == MENSAGEM {
                        mostrar();
                    }
                }
            });
            true
        }
        // Sem como garantir instância única: segue assim mesmo.
        Err(e) => {
            eprintln!("instância única indisponível: {e}");
            true
        }
    }
}
