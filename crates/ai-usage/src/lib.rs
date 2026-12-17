//! Uso das suas assinaturas de IA: cada provedor sabe validar o próprio token e
//! devolver as janelas de limite com utilização (0..1) e horário de reset.
//!
//! Portado do AI Notch, sem Tauri e sem runtime assíncrono: a API é síncrona e
//! foi feita para rodar numa única thread de trabalho. Por isso não há trava
//! sobre o arquivo de contas: quem chama garante que só uma thread o usa.
//!
//! Para adicionar outra IA, crie `<nome>.rs` com `INFO` + `uso(...)` e registre
//! em [`PROVEDORES`], [`validar_token`] e `buscar_uso`.

mod antigravity;
mod claude;
mod cofre;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub struct JanelaUso {
    pub rotulo: String,
    /// Fração usada (0..1). `None` quando o provedor não informou.
    pub utilizacao: Option<f64>,
    /// Epoch em milissegundos.
    pub reseta_em: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ProvedorInfo {
    pub id: &'static str,
    pub rotulo: &'static str,
    pub rotulo_token: &'static str,
    pub exemplo_token: &'static str,
    pub ajuda: &'static str,
    pub passos: &'static [&'static str],
    /// `false`: não pede token, lê os dados deste computador.
    pub usa_token: bool,
}

pub use antigravity::{conta as conta_local, ID_CONTA as ID_CONTA_LOCAL};

pub const PROVEDORES: [&ProvedorInfo; 2] = [&claude::INFO, &antigravity::INFO];

pub fn provedor(id: &str) -> Option<&'static ProvedorInfo> {
    PROVEDORES.iter().copied().find(|p| p.id == id)
}

/// Metadados de uma conta. O token nunca fica aqui: vai para o cofre do sistema.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conta {
    pub id: String,
    pub provedor: String,
    pub rotulo: String,
    /// Quanto a assinatura custa por mês (ex.: 100 = Claude Max US$ 100).
    pub plano_usd_mensal: Option<f64>,
}

/// Um token vai direto no header Authorization, que só aceita ASCII visível.
/// Validar aqui dá uma mensagem clara em vez de um erro HTTP ilegível depois.
pub fn validar_token(provedor: &str, token: &str) -> Result<(), String> {
    if token.is_empty() {
        return Err("Informe o token.".into());
    }
    if token.chars().any(char::is_whitespace) {
        return Err("O token não pode conter espaços ou quebras de linha.".into());
    }
    if !token.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return Err("O token tem caracteres inválidos — copie-o novamente.".into());
    }
    let (info, valido) = match provedor {
        claude::ID => (&claude::INFO, claude::token_valido(token)),
        antigravity::ID => return Err("O Google Antigravity não usa token.".into()),
        outro => return Err(format!("IA desconhecida: {outro}")),
    };
    if !valido {
        return Err(format!("Token inválido para {}. Esperado algo como \"{}\".", info.rotulo, info.exemplo_token));
    }
    Ok(())
}

fn agente() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build()
}

fn novo_id() -> String {
    use rand::Rng;
    let sufixo: u64 = rand::thread_rng().gen();
    format!("{:x}{:x}", agora_ms(), sufixo)
}

pub fn agora_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Onde ficam as contas (config) e o arquivo reserva de tokens (dados).
pub struct Armazem {
    dir_config: PathBuf,
    dir_dados: PathBuf,
}

impl Armazem {
    /// Pastas padrão do sistema (ex.: `~/.config/open-turzx` no Linux, `%APPDATA%` no Windows).
    pub fn padrao() -> Result<Self, String> {
        let dirs = directories::ProjectDirs::from("dev", "rafi", "open-turzx")
            .ok_or("Não encontrei a pasta de configuração do usuário.")?;
        Ok(Self { dir_config: dirs.config_dir().into(), dir_dados: dirs.data_dir().into() })
    }

    /// Tudo dentro de uma pasta só (útil em testes e em modo portátil).
    pub fn em(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Self { dir_config: dir.clone(), dir_dados: dir }
    }

    fn arquivo_contas(&self) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.dir_config).map_err(|e| e.to_string())?;
        Ok(self.dir_config.join("contas-ia.json"))
    }

    pub(crate) fn dir_dados(&self) -> &Path {
        &self.dir_dados
    }

    pub fn contas(&self) -> Result<Vec<Conta>, String> {
        match std::fs::read_to_string(self.arquivo_contas()?) {
            Ok(texto) => serde_json::from_str(&texto).map_err(|e| format!("contas-ia.json inválido: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.to_string()),
        }
    }

    fn gravar_contas(&self, contas: &[Conta]) -> Result<(), String> {
        let texto = serde_json::to_string_pretty(contas).map_err(|e| e.to_string())?;
        std::fs::write(self.arquivo_contas()?, texto).map_err(|e| e.to_string())
    }

    /// Mesmo provedor + mesmo nome = reconectar a conta, não duplicar.
    fn registrar(&self, provedor: &str, rotulo: &str, plano_usd_mensal: Option<f64>) -> Result<Conta, String> {
        let mut contas = self.contas()?;
        let conta = match contas.iter_mut().find(|c| c.provedor == provedor && c.rotulo.eq_ignore_ascii_case(rotulo)) {
            Some(existente) => {
                existente.plano_usd_mensal = plano_usd_mensal;
                existente.clone()
            }
            None => {
                let conta = Conta { id: novo_id(), provedor: provedor.into(), rotulo: rotulo.into(), plano_usd_mensal };
                contas.push(conta.clone());
                conta
            }
        };
        self.gravar_contas(&contas)?;
        Ok(conta)
    }

    pub fn salvar_conta(&self, provedor: &str, rotulo: &str, token: &str, plano_usd_mensal: Option<f64>) -> Result<Conta, String> {
        let token = token.trim();
        validar_token(provedor, token)?;
        let rotulo = rotulo.trim();
        if rotulo.is_empty() {
            return Err("Dê um nome para a conta (ex.: Pessoal, Trabalho).".into());
        }
        let conta = self.registrar(provedor, rotulo, plano_usd_mensal)?;
        cofre::salvar(self, &conta.id, token)?;
        Ok(conta)
    }

    pub fn remover_conta(&self, id: &str) -> Result<(), String> {
        let mut contas = self.contas()?;
        // Contas do antigo login Google deixam para trás o cliente OAuth no cofre.
        if contas.iter().any(|c| c.id == id && c.provedor == antigravity::ID && c.id != ID_CONTA_LOCAL) {
            cofre::remover(self, "antigravity-cliente-oauth")?;
        }
        contas.retain(|c| c.id != id);
        self.gravar_contas(&contas)?;
        cofre::remover(self, id)
    }

    /// Passa a acompanhar o Antigravity deste computador, sem login. É opcional
    /// e sai da lista como qualquer outra conta. Sem nome, fica "Este
    /// computador"; adicionar de novo com outro nome a renomeia.
    pub fn adicionar_conta_local(&self, rotulo: &str) -> Result<Conta, String> {
        let mut local = antigravity::conta().ok_or("Não encontrei o Antigravity neste computador (~/.gemini).")?;
        if !rotulo.trim().is_empty() {
            local.rotulo = rotulo.trim().into();
        }
        let mut contas = self.contas()?;
        match contas.iter_mut().find(|c| c.id == local.id) {
            Some(existente) => existente.rotulo.clone_from(&local.rotulo),
            None => contas.push(local.clone()),
        }
        self.gravar_contas(&contas)?;
        Ok(local)
    }

    pub fn uso(&self, conta: &Conta) -> Result<Vec<JanelaUso>, String> {
        if conta.id == ID_CONTA_LOCAL {
            return antigravity::uso(&agente());
        }
        if conta.provedor == antigravity::ID {
            return Err("O login Google foi removido do app. Remova esta conta e use \"Usar este computador\".".into());
        }
        let token = cofre::ler(self, &conta.id)?;
        self.buscar_uso(&conta.provedor, &token)
    }

    /// Testa um token antes de salvar, para a tela de configuração avisar na hora.
    pub fn testar_token(&self, provedor: &str, token: &str) -> Result<Vec<JanelaUso>, String> {
        let token = token.trim();
        validar_token(provedor, token)?;
        self.buscar_uso(provedor, token)
    }

    fn buscar_uso(&self, provedor: &str, token: &str) -> Result<Vec<JanelaUso>, String> {
        let agente = agente();
        match provedor {
            claude::ID => claude::uso(&agente, token),
            outro => Err(format!("IA desconhecida: {outro}")),
        }
    }

}

/// Pior caso entre janelas: limites não somam, importa o mais perto de estourar.
pub fn pior_janela(janelas: &[JanelaUso]) -> Option<&JanelaUso> {
    janelas
        .iter()
        .filter(|j| j.utilizacao.is_some())
        .max_by(|a, b| a.utilizacao.partial_cmp(&b.utilizacao).unwrap_or(std::cmp::Ordering::Equal))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasta_temporaria(nome: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("open-turzx-teste-{nome}-{}", novo_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn valida_formato_dos_tokens() {
        assert!(validar_token("claude", "sk-ant-oat01-abc_DEF-123").is_ok());
        assert!(validar_token("claude", "sk-ant-oat01 abc").is_err());
        assert!(validar_token("claude", "1//abc").is_err());
        assert!(validar_token("antigravity", "1//09abc.def-_").is_err());
        assert!(validar_token("outra", "x").is_err());
        assert!(validar_token("claude", "").is_err());
    }

    #[test]
    fn registrar_reconecta_em_vez_de_duplicar() {
        let dir = pasta_temporaria("contas");
        let armazem = Armazem::em(&dir);
        assert!(armazem.contas().unwrap().is_empty());
        let a = armazem.registrar("claude", "Pessoal", None).unwrap();
        let b = armazem.registrar("claude", "pessoal", Some(100.0)).unwrap();
        armazem.registrar("antigravity", "Pessoal", None).unwrap();
        assert_eq!(a.id, b.id);
        let contas = armazem.contas().unwrap();
        assert_eq!(contas.len(), 2);
        assert_eq!(contas[0].plano_usd_mensal, Some(100.0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pior_janela_ignora_sem_dado() {
        let j = |u: Option<f64>| JanelaUso { rotulo: "x".into(), utilizacao: u, reseta_em: None };
        let janelas = [j(Some(0.2)), j(None), j(Some(0.9))];
        assert_eq!(pior_janela(&janelas).unwrap().utilizacao, Some(0.9));
        assert!(pior_janela(&[j(None)]).is_none());
    }
}
