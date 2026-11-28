use crate::{JanelaUso, ProvedorInfo};

pub const ID: &str = "claude";

const URL_MENSAGENS: &str = "https://api.anthropic.com/v1/messages";

/// Modelo usado na consulta de 1 token. Pode ser trocado sem recompilar, caso
/// este ID seja aposentado: `OPEN_TURZX_CLAUDE_MODELO=<id>`.
const MODELO_CONSULTA: &str = "claude-haiku-4-5-20251001";

pub const INFO: ProvedorInfo = ProvedorInfo {
    id: ID,
    rotulo: "Claude Code",
    rotulo_token: "Token OAuth",
    exemplo_token: "sk-ant-oat01-...",
    ajuda: "Gere com o comando `claude setup-token` na CLI do Claude Code.",
    passos: &[
        "Instale a CLI, se ainda não tiver: npm install -g @anthropic-ai/claude-code",
        "No terminal, rode: claude setup-token",
        "Faça login na conta Anthropic pelo link que abrir no navegador",
        "Copie o token gerado (começa com sk-ant-oat01-...)",
        "Cole no campo do token e clique em Salvar",
    ],
    login_navegador: false,
};

pub fn token_valido(token: &str) -> bool {
    token
        .strip_prefix("sk-ant-")
        .is_some_and(|resto| !resto.is_empty() && resto.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

/// Lê as janelas a partir dos headers `anthropic-ratelimit-unified-*`.
pub(crate) fn janelas_dos_headers(header: impl Fn(&str) -> Option<String>) -> Vec<JanelaUso> {
    let numero = |nome: String| header(&nome).and_then(|v| v.trim().parse::<f64>().ok());
    let janela = |prefixo: &str, rotulo: &str| JanelaUso {
        rotulo: rotulo.into(),
        utilizacao: numero(format!("anthropic-ratelimit-unified-{prefixo}-utilization")),
        // O header vem em epoch segundos (ex.: "1786151400"), não ISO 8601.
        reseta_em: numero(format!("anthropic-ratelimit-unified-{prefixo}-reset")).map(|s| (s * 1000.0) as i64),
    };
    vec![janela("5h", "Janela de 5 horas"), janela("7d", "Janela de 7 dias")]
}

/// A Anthropic devolve o consumo da assinatura nos headers de qualquer
/// resposta; uma mensagem de 1 token é a forma mais barata de lê-los.
pub fn uso(agente: &ureq::Agent, token: &str) -> Result<Vec<JanelaUso>, String> {
    let modelo = std::env::var("OPEN_TURZX_CLAUDE_MODELO").unwrap_or_else(|_| MODELO_CONSULTA.into());
    let resposta = agente
        .post(URL_MENSAGENS)
        .set("authorization", &format!("Bearer {token}"))
        .set("anthropic-version", "2023-06-01")
        .send_json(serde_json::json!({
            "model": modelo,
            "max_tokens": 1,
            "messages": [{ "role": "user", "content": "hi" }],
        }));

    let resposta = match resposta {
        Ok(r) => r,
        // 429 é justamente "limite estourado": os headers continuam válidos.
        Err(ureq::Error::Status(429, r)) => r,
        Err(ureq::Error::Status(401 | 403, _)) => {
            return Err("Token do Claude recusado — gere outro com `claude setup-token`.".into())
        }
        Err(ureq::Error::Status(codigo, _)) => return Err(format!("Falha ao consultar uso do Claude (status {codigo})")),
        Err(e) => return Err(format!("Sem conexão com a API da Anthropic: {e}")),
    };

    let janelas = janelas_dos_headers(|nome| resposta.header(nome).map(str::to_owned));
    if janelas.iter().all(|j| j.utilizacao.is_none()) {
        return Err("A Anthropic respondeu sem os dados de uso da assinatura (o formato pode ter mudado).".into());
    }
    Ok(janelas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_janelas_dos_headers() {
        let headers = [
            ("anthropic-ratelimit-unified-5h-utilization", "0.42"),
            ("anthropic-ratelimit-unified-5h-reset", "1786151400"),
            ("anthropic-ratelimit-unified-7d-utilization", "0.9"),
        ];
        let janelas = janelas_dos_headers(|n| headers.iter().find(|(k, _)| *k == n).map(|(_, v)| v.to_string()));
        assert_eq!(janelas[0].utilizacao, Some(0.42));
        assert_eq!(janelas[0].reseta_em, Some(1_786_151_400_000));
        assert_eq!(janelas[1].utilizacao, Some(0.9));
        assert_eq!(janelas[1].reseta_em, None);
    }
}
