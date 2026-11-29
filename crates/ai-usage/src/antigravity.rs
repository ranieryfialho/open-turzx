use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{cofre, Armazem, JanelaUso, ProvedorInfo};

pub const ID: &str = "antigravity";

/// O open-turzx não traz credenciais do Google embutidas: cada usuário cria o
/// próprio cliente OAuth (tipo "App para computador") e cola o Client ID e o
/// Client Secret em Minhas IAs. Eles ficam no cofre do sistema.
const CHAVE_COFRE_CLIENTE: &str = "antigravity-cliente-oauth";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClienteOAuth {
    pub client_id: String,
    pub client_secret: String,
}

const SEM_CLIENTE: &str =
    "Configure o Client ID e o Client Secret do Google em Minhas IAs → Google Antigravity antes de conectar.";

pub fn cliente_oauth(armazem: &Armazem) -> Result<ClienteOAuth, String> {
    let json = cofre::ler(armazem, CHAVE_COFRE_CLIENTE).map_err(|_| SEM_CLIENTE.to_string())?;
    serde_json::from_str(&json).map_err(|_| SEM_CLIENTE.to_string())
}

pub fn salvar_cliente_oauth(armazem: &Armazem, client_id: &str, client_secret: &str) -> Result<(), String> {
    let client_id = client_id.trim();
    let client_secret = client_secret.trim();
    let visivel = |t: &str| !t.is_empty() && t.bytes().all(|b| (0x21..=0x7e).contains(&b));
    if !visivel(client_id) || !client_id.ends_with(".apps.googleusercontent.com") {
        return Err("Client ID inválido: ele termina com \".apps.googleusercontent.com\".".into());
    }
    if !visivel(client_secret) {
        return Err("Client Secret inválido: copie de novo do Google Cloud, sem espaços.".into());
    }
    let cliente = ClienteOAuth { client_id: client_id.into(), client_secret: client_secret.into() };
    cofre::salvar(armazem, CHAVE_COFRE_CLIENTE, &serde_json::to_string(&cliente).map_err(|e| e.to_string())?)
}

pub fn remover_cliente_oauth(armazem: &Armazem) -> Result<(), String> {
    cofre::remover(armazem, CHAVE_COFRE_CLIENTE)
}

const PORTA_CALLBACK: u16 = 51121;
const URL_AUTORIZACAO: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const URL_TOKEN: &str = "https://oauth2.googleapis.com/token";
const URL_LOAD_CODE_ASSIST: &str = "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
const URL_MODELOS: &str = "https://cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels";
// Só escopos comuns: um cliente OAuth criado pelo usuário não pode pedir os
// escopos internos que o app oficial usa.
const ESCOPOS: [&str; 3] = [
    "https://www.googleapis.com/auth/cloud-platform",
    "https://www.googleapis.com/auth/userinfo.email",
    "https://www.googleapis.com/auth/userinfo.profile",
];

pub const INFO: ProvedorInfo = ProvedorInfo {
    id: ID,
    rotulo: "Google Antigravity",
    rotulo_token: "Refresh Token",
    exemplo_token: "1//09....",
    ajuda: "Use \"Entrar com Google\": o app abre o navegador e guarda o acesso sozinho.",
    passos: &[
        "No Google Cloud Console, crie um cliente OAuth do tipo \"App para computador\"",
        "Cole o Client ID e o Client Secret aqui e salve",
        "Clique em \"Entrar com Google\" e faça login com a conta das cotas do Antigravity",
        "Autorize o acesso e volte para o app: a conta aparece na lista",
    ],
    login_navegador: true,
};

pub fn token_valido(token: &str) -> bool {
    // Refresh tokens do Google começam com "1//" e não têm formato fixo depois.
    token
        .strip_prefix("1//")
        .is_some_and(|resto| !resto.is_empty() && resto.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)))
}

#[derive(Deserialize)]
struct RespostaToken {
    access_token: Option<String>,
    refresh_token: Option<String>,
}

fn renovar_access_token(agente: &ureq::Agent, oauth: &ClienteOAuth, refresh_token: &str) -> Result<String, String> {
    let resposta = agente
        .post(URL_TOKEN)
        .send_form(&[
            ("client_id", oauth.client_id.as_str()),
            ("client_secret", oauth.client_secret.as_str()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .map_err(|e| match e {
            ureq::Error::Status(codigo, _) => {
                format!("Falha ao renovar o acesso do Antigravity (status {codigo}) — entre com o Google de novo")
            }
            outro => format!("Sem conexão com o Google: {outro}"),
        })?;
    let corpo: RespostaToken = resposta.into_json().map_err(|e| e.to_string())?;
    corpo.access_token.ok_or_else(|| "Resposta do Google sem access_token".into())
}

fn post_json(agente: &ureq::Agent, url: &str, access_token: &str, corpo: serde_json::Value) -> Result<serde_json::Value, String> {
    agente
        .post(url)
        .set("authorization", &format!("Bearer {access_token}"))
        .set("user-agent", "antigravity/windows/amd64")
        .send_json(corpo)
        .map_err(|e| match e {
            ureq::Error::Status(codigo, resposta) => erro_da_api(url, codigo, resposta.into_json().unwrap_or_default()),
            outro => format!("Sem conexão com o Google: {outro}"),
        })?
        .into_json()
        .map_err(|e| e.to_string())
}

/// Só o código não diz o motivo de um 403; o Google explica em `error.message`.
fn erro_da_api(url: &str, codigo: u16, corpo: serde_json::Value) -> String {
    let metodo = url.rsplit(':').next().unwrap_or_default();
    let mut texto = format!("Falha ao consultar uso do Antigravity (status {codigo} em {metodo})");
    if let Some(motivo) = corpo["error"]["message"].as_str() {
        texto.push_str(": ");
        // A mensagem original é longa demais para o cartão e manda ativar uma API privada.
        if motivo.contains("Cloud Code Private API has not been used") {
            texto.push_str("o projeto do seu cliente OAuth não tem acesso à API de cota (cloudcode-pa).");
        } else {
            texto.extend(motivo.chars().take(160));
        }
    }
    texto
}

pub(crate) fn projeto(assist: &serde_json::Value) -> String {
    match &assist["cloudaicompanionProject"] {
        serde_json::Value::String(s) => s.clone(),
        outro => outro["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// O Antigravity não tem janelas globais 5h/semanal como o Claude: a cota é
/// por modelo (`remainingFraction`). O modelo mais perto do limite vira o
/// "pior caso" da única janela que a API oferece. Sem janela semanal real,
/// uma segunda entrada seria dado inventado.
pub(crate) fn pior_modelo(modelos: &serde_json::Value) -> JanelaUso {
    let mut pior = JanelaUso { rotulo: "Janela de 5 horas".into(), utilizacao: None, reseta_em: None };
    if let Some(mapa) = modelos["models"].as_object() {
        for modelo in mapa.values() {
            let Some(restante) = modelo["quotaInfo"]["remainingFraction"].as_f64() else { continue };
            let usado = 1.0 - restante;
            if pior.utilizacao.is_none_or(|u| usado > u) {
                pior.utilizacao = Some(usado);
                pior.reseta_em = modelo["quotaInfo"]["resetTime"]
                    .as_str()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.timestamp_millis());
            }
        }
    }
    pior
}

pub fn uso(agente: &ureq::Agent, oauth: &ClienteOAuth, refresh_token: &str) -> Result<Vec<JanelaUso>, String> {
    let access_token = renovar_access_token(agente, oauth, refresh_token)?;
    let assist = post_json(agente, URL_LOAD_CODE_ASSIST, &access_token, serde_json::json!({ "metadata": { "ideType": "ANTIGRAVITY" } }))?;
    let modelos = post_json(agente, URL_MODELOS, &access_token, serde_json::json!({ "project": projeto(&assist) }))?;
    let janela = pior_modelo(&modelos);
    if janela.utilizacao.is_none() {
        return Err("O Google respondeu sem cotas de modelos (o formato pode ter mudado).".into());
    }
    Ok(vec![janela])
}

fn aleatorio_base64(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// Login OAuth com PKCE e redirect para um servidor local (loopback).
pub fn login_pelo_navegador(armazem: &Armazem) -> Result<String, String> {
    let oauth = cliente_oauth(armazem)?;
    let redirect = format!("http://localhost:{PORTA_CALLBACK}/oauth-callback");
    let verificador = aleatorio_base64(32);
    let desafio = URL_SAFE_NO_PAD.encode(Sha256::digest(verificador.as_bytes()));
    let estado = aleatorio_base64(16);

    let mut url = url::Url::parse(URL_AUTORIZACAO).expect("URL de autorização fixa e válida");
    url.query_pairs_mut()
        .append_pair("client_id", &oauth.client_id)
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_type", "code")
        .append_pair("scope", &ESCOPOS.join(" "))
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("code_challenge", &desafio)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &estado);

    // "localhost" pode resolver para IPv4 ou IPv6 conforme o navegador; e no
    // Windows um socket IPv6 não aceita IPv4. Escutamos nos dois.
    let ouvintes: Vec<TcpListener> = [TcpListener::bind(("127.0.0.1", PORTA_CALLBACK)), TcpListener::bind(("::1", PORTA_CALLBACK))]
        .into_iter()
        .flatten()
        .filter(|l| l.set_nonblocking(true).is_ok())
        .collect();
    if ouvintes.is_empty() {
        return Err(format!("A porta {PORTA_CALLBACK} está em uso — feche outro login do Antigravity e tente de novo."));
    }

    open::that(url.as_str()).map_err(|e| format!("Não consegui abrir o navegador: {e}"))?;

    let limite = Instant::now() + Duration::from_secs(300);
    let codigo = 'espera: loop {
        if Instant::now() > limite {
            return Err("O login demorou demais (5 min). Tente de novo.".into());
        }
        for ouvinte in &ouvintes {
            match ouvinte.accept() {
                Ok((conexao, _)) => {
                    if let Some(resultado) = tratar_callback(conexao, &estado) {
                        break 'espera resultado?;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => {}
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };

    let resposta = crate::agente()
        .post(URL_TOKEN)
        .send_form(&[
            ("client_id", oauth.client_id.as_str()),
            ("client_secret", oauth.client_secret.as_str()),
            ("code", codigo.as_str()),
            ("code_verifier", verificador.as_str()),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect.as_str()),
        ])
        .map_err(|e| match e {
            ureq::Error::Status(codigo, _) => format!("O Google recusou o código de login (status {codigo})"),
            outro => outro.to_string(),
        })?;
    let corpo: RespostaToken = resposta.into_json().map_err(|e| e.to_string())?;
    corpo
        .refresh_token
        .ok_or_else(|| "O Google não devolveu refresh token. Remova o acesso do app na conta Google e tente de novo.".into())
}

/// Responde ao navegador e devolve o código. `None` = requisição que não é o
/// callback (ex.: /favicon.ico), então seguimos esperando.
fn tratar_callback(mut conexao: TcpStream, estado_esperado: &str) -> Option<Result<String, String>> {
    let _ = conexao.set_nonblocking(false);
    let _ = conexao.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = vec![0u8; 8192];
    let lidos = conexao.read(&mut buf).ok()?;
    let requisicao = String::from_utf8_lossy(&buf[..lidos]);
    let caminho = requisicao.lines().next()?.split_whitespace().nth(1)?;
    let url = url::Url::parse(&format!("http://localhost{caminho}")).ok()?;

    if url.path() != "/oauth-callback" {
        let _ = conexao.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    }

    let parametro = |nome: &str| url.query_pairs().find(|(k, _)| k == nome).map(|(_, v)| v.into_owned());
    let resultado = match (parametro("error"), parametro("code"), parametro("state")) {
        (Some(erro), _, _) => Err(format!("Login cancelado: {erro}")),
        (None, Some(codigo), Some(estado)) if estado == estado_esperado => Ok(codigo),
        _ => Err("Resposta de login inválida (state não confere).".to_string()),
    };

    let (titulo, texto) = match &resultado {
        Ok(_) => ("Conta conectada!", "Pode fechar esta aba e voltar para o open-turzx."),
        Err(_) => ("Não deu certo", "Volte para o open-turzx e tente de novo."),
    };
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>open-turzx</title><body style=\"font-family:system-ui;background:#0a0c11;color:#e8ecf4;display:grid;place-items:center;height:100vh;margin:0\"><div style=text-align:center><h1>{titulo}</h1><p>{texto}</p></div>"
    );
    let resposta = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = conexao.write_all(resposta.as_bytes());
    Some(resultado)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn modelo_mais_perto_do_limite_vira_a_janela() {
        let modelos = json!({ "models": {
            "a": { "quotaInfo": { "remainingFraction": 0.8, "resetTime": "2026-11-28T15:00:00Z" } },
            "b": { "quotaInfo": { "remainingFraction": 0.25, "resetTime": "2026-11-28T18:30:00Z" } },
            "c": { "semCota": true },
        }});
        let j = pior_modelo(&modelos);
        assert!((j.utilizacao.unwrap() - 0.75).abs() < 1e-9);
        assert_eq!(j.reseta_em, Some(chrono::DateTime::parse_from_rfc3339("2026-11-28T18:30:00Z").unwrap().timestamp_millis()));
        assert_eq!(pior_modelo(&json!({})).utilizacao, None);
    }

    #[test]
    fn erro_da_api_mostra_o_motivo_do_google() {
        let url = "https://exemplo.test/v1internal:fetchAvailableModels";
        let erro = erro_da_api(url, 403, json!({ "error": { "message": "sem permissão" } }));
        assert_eq!(erro, "Falha ao consultar uso do Antigravity (status 403 em fetchAvailableModels): sem permissão");
        assert!(erro_da_api(url, 500, json!(null)).ends_with("(status 500 em fetchAvailableModels)"));
        let privada = json!({ "error": { "message": "Cloud Code Private API has not been used in project 1 before or it is disabled." } });
        assert!(erro_da_api(url, 403, privada).ends_with("não tem acesso à API de cota (cloudcode-pa)."));
    }

    #[test]
    fn projeto_aceita_texto_ou_objeto() {
        assert_eq!(projeto(&json!({ "cloudaicompanionProject": "p-1" })), "p-1");
        assert_eq!(projeto(&json!({ "cloudaicompanionProject": { "id": "p-2" } })), "p-2");
        assert_eq!(projeto(&json!({})), "");
    }
}
