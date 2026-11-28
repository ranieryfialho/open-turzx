//! Preferências da interface, guardadas entre execuções.
//!
//! Arquivo `preferencias.conf` (uma `chave=valor` por linha) na pasta de
//! configuração do usuário: `~/.config/open-turzx/` no Linux e
//! `%APPDATA%\rafi\open-turzx\config\` no Windows. Chaves desconhecidas ou
//! inválidas são ignoradas, e as ausentes ficam com o valor padrão.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct Preferencias {
    /// Nome do tema (sobrevive a mudanças na ordem da lista).
    pub tema: String,
    pub brilho: f32,
    pub paisagem: bool,
    pub girar: bool,
    pub pagina_ia: bool,
    pub pagina_perifericos: bool,
    pub rotacao_auto: bool,
    pub rotacao_segundos: i32,
    /// Cadeado da prévia: display parado na `pagina`.
    pub travada: bool,
    /// Página do display ao fechar (nome mostrado, ex.: "Sistema").
    pub pagina: String,
    /// Fechar a janela mantém o app rodando.
    pub segundo_plano: bool,
}

impl Default for Preferencias {
    fn default() -> Self {
        Self {
            tema: String::new(),
            brilho: 80.0,
            paisagem: false,
            girar: false,
            pagina_ia: true,
            pagina_perifericos: true,
            rotacao_auto: true,
            rotacao_segundos: 30,
            travada: false,
            pagina: String::new(),
            segundo_plano: true,
        }
    }
}

fn caminho() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "rafi", "open-turzx").map(|d| d.config_dir().join("preferencias.conf"))
}

impl Preferencias {
    pub fn carregar() -> Self {
        caminho().and_then(|c| std::fs::read_to_string(c).ok()).map(|t| Self::de_texto(&t)).unwrap_or_default()
    }

    pub fn salvar(&self) -> std::io::Result<()> {
        let Some(c) = caminho() else { return Ok(()) };
        if let Some(pasta) = c.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        // Grava num temporário e renomeia: um travamento no meio não corrompe o arquivo.
        let tmp = c.with_extension("conf.tmp");
        std::fs::write(&tmp, self.para_texto())?;
        std::fs::rename(tmp, c)
    }

    fn de_texto(texto: &str) -> Self {
        let mut p = Self::default();
        for linha in texto.lines() {
            let Some((chave, valor)) = linha.split_once('=') else { continue };
            let valor = valor.trim();
            let booleano = || match valor {
                "true" | "1" | "sim" => Some(true),
                "false" | "0" | "nao" | "não" => Some(false),
                _ => None,
            };
            match chave.trim() {
                "tema" => p.tema = valor.to_string(),
                "brilho" => p.brilho = valor.parse::<f32>().map(|b| b.clamp(0.0, 100.0)).unwrap_or(p.brilho),
                "paisagem" => p.paisagem = booleano().unwrap_or(p.paisagem),
                "girar_180" => p.girar = booleano().unwrap_or(p.girar),
                "pagina_ias" => p.pagina_ia = booleano().unwrap_or(p.pagina_ia),
                "pagina_perifericos" => p.pagina_perifericos = booleano().unwrap_or(p.pagina_perifericos),
                "rotacao_auto" => p.rotacao_auto = booleano().unwrap_or(p.rotacao_auto),
                "pagina_travada" => p.travada = booleano().unwrap_or(p.travada),
                "pagina" => p.pagina = valor.to_string(),
                "segundo_plano" => p.segundo_plano = booleano().unwrap_or(p.segundo_plano),
                "rotacao_segundos" => {
                    p.rotacao_segundos = valor.parse::<i32>().map(|s| s.clamp(5, 3600)).unwrap_or(p.rotacao_segundos)
                }
                _ => {}
            }
        }
        p
    }

    fn para_texto(&self) -> String {
        format!(
            "# Preferências do open-turzx (geradas pelo app)\n\
             tema={}\nbrilho={:.0}\npaisagem={}\ngirar_180={}\npagina_ias={}\n\
             pagina_perifericos={}\nrotacao_auto={}\nrotacao_segundos={}\npagina_travada={}\npagina={}\nsegundo_plano={}\n",
            self.tema,
            self.brilho,
            self.paisagem,
            self.girar,
            self.pagina_ia,
            self.pagina_perifericos,
            self.rotacao_auto,
            self.rotacao_segundos,
            self.travada,
            self.pagina,
            self.segundo_plano
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_e_volta() {
        let p = Preferencias {
            tema: "Oceano".into(),
            brilho: 55.0,
            paisagem: true,
            girar: true,
            pagina_ia: false,
            pagina_perifericos: true,
            rotacao_auto: false,
            rotacao_segundos: 120,
            travada: true,
            pagina: "Minhas IAs".into(),
            segundo_plano: false,
        };
        assert_eq!(Preferencias::de_texto(&p.para_texto()), p);
    }

    #[test]
    fn tolera_lixo() {
        let p = Preferencias::de_texto("brilho=abc\nrotacao_segundos=1\nxyz\nchave_nova=1\npaisagem=talvez");
        assert_eq!(p.brilho, 80.0);
        assert_eq!(p.rotacao_segundos, 5);
        assert!(!p.paisagem);
    }
}
