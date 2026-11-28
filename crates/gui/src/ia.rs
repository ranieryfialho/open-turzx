//! Ponte entre o uso das IAs (thread de trabalho, rede e cofre) e a interface.
//!
//! A thread `ia-uso` é a única que toca no `Armazem`. A interface manda
//! `Comando`s por um canal e recebe `Evento`s no event loop do Slint; o estado
//! visível fica num thread-local da thread da interface.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use chrono::TimeZone;
use open_turzx_ai_usage::{agora_ms, provedor, Armazem, Conta, JanelaUso, PROVEDORES};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

use crate::{AppWindow, IaConta, IaJanela, IaProvedor};

/// Cada consulta do Claude é uma requisição real à API (conta um pouco no limite).
const INTERVALO: Duration = Duration::from_secs(5 * 60);

enum Comando {
    Recarregar,
    Testar { provedor: String, token: String },
    Salvar { provedor: String, rotulo: String, token: String },
    Remover(String),
    LoginGoogle { rotulo: String },
    SalvarClienteGoogle { client_id: String, client_secret: String },
    RemoverClienteGoogle,
}

struct Aviso {
    ok: bool,
    texto: String,
    /// Limpa os campos secretos do formulário (token, client secret).
    limpar: bool,
    /// A operação ainda está em andamento (mantém os botões desabilitados).
    ocupado: bool,
}

enum Evento {
    Contas(Vec<Conta>),
    Carregando(String),
    Uso { id: String, resultado: Result<Vec<JanelaUso>, String>, em: i64 },
    Aviso(Aviso),
    ClienteGoogle(Option<String>),
}

fn aviso(ok: bool, texto: impl Into<String>) -> Evento {
    Evento::Aviso(Aviso { ok, texto: texto.into(), limpar: false, ocupado: false })
}

#[derive(Clone)]
struct ContaUi {
    conta: Conta,
    janelas: Vec<JanelaUso>,
    erro: Option<String>,
    carregando: bool,
    checado_em: Option<i64>,
}

thread_local! {
    static CONTAS: RefCell<Vec<ContaUi>> = const { RefCell::new(Vec::new()) };
    static MODELO: Rc<VecModel<IaConta>> = Rc::new(VecModel::default());
}

/// Liga a página "Minhas IAs" e inicia a thread de consulta.
/// Em `demo`, mostra contas fictícias e não acessa rede nem cofre.
pub fn conectar(ui: &AppWindow, demo: bool) {
    let provedores: Vec<IaProvedor> = PROVEDORES
        .iter()
        .map(|p| IaProvedor {
            id: p.id.into(),
            nome: p.rotulo.into(),
            rotulo_token: p.rotulo_token.into(),
            exemplo: p.exemplo_token.into(),
            ajuda: p.ajuda.into(),
            passos: p.passos.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>().join("\n").into(),
            login_navegador: p.login_navegador,
        })
        .collect();
    ui.set_ia_provedores(ModelRc::new(VecModel::from(provedores)));
    MODELO.with(|m| ui.set_ia_contas(ModelRc::from(m.clone())));

    if demo {
        preencher_demo();
        return;
    }

    let (tx, rx) = mpsc::channel::<Comando>();
    let fraca = ui.as_weak();
    std::thread::Builder::new()
        .name("ia-uso".into())
        .spawn(move || trabalhar(rx, fraca))
        .expect("não foi possível iniciar a thread de uso das IAs");

    let enviar = move |ui: &Weak<AppWindow>, comando: Comando, mostrar_ocupado: bool| {
        if mostrar_ocupado {
            if let Some(ui) = ui.upgrade() {
                ui.set_ia_ocupado(true);
                ui.set_ia_aviso(SharedString::new());
            }
        }
        let _ = tx.send(comando);
    };
    let enviar = Rc::new(enviar);
    let s = |s: SharedString| s.to_string();

    ui.on_ia_recarregar({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move || enviar(&ui, Comando::Recarregar, false)
    });
    ui.on_ia_testar({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move |provedor, token| enviar(&ui, Comando::Testar { provedor: s(provedor), token: s(token) }, true)
    });
    ui.on_ia_salvar({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move |provedor, rotulo, token| {
            enviar(&ui, Comando::Salvar { provedor: s(provedor), rotulo: s(rotulo), token: s(token) }, true)
        }
    });
    ui.on_ia_remover({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move |id| enviar(&ui, Comando::Remover(s(id)), false)
    });
    ui.on_ia_login_google({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move |rotulo| enviar(&ui, Comando::LoginGoogle { rotulo: s(rotulo) }, true)
    });
    ui.on_ia_salvar_cliente({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move |id, secret| {
            enviar(&ui, Comando::SalvarClienteGoogle { client_id: s(id), client_secret: s(secret) }, true)
        }
    });
    ui.on_ia_remover_cliente({
        let (enviar, ui) = (enviar.clone(), ui.as_weak());
        move || enviar(&ui, Comando::RemoverClienteGoogle, false)
    });
}

fn trabalhar(rx: Receiver<Comando>, ui: Weak<AppWindow>) {
    let enviar = |evento: Evento| {
        let _ = ui.upgrade_in_event_loop(move |ui| aplicar(&ui, evento));
    };

    let armazem = match Armazem::padrao() {
        Ok(a) => a,
        Err(e) => return enviar(aviso(false, e)),
    };
    enviar(Evento::ClienteGoogle(armazem.cliente_antigravity()));
    recarregar(&armazem, &enviar);

    loop {
        let comando = match rx.recv_timeout(INTERVALO) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => Comando::Recarregar,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match comando {
            Comando::Recarregar => recarregar(&armazem, &enviar),
            Comando::Testar { provedor, token } => enviar(match armazem.testar_token(&provedor, &token) {
                Ok(janelas) => aviso(true, format!("Token válido. {}", resumo(&janelas))),
                Err(e) => aviso(false, e),
            }),
            Comando::Salvar { provedor, rotulo, token } => match armazem.salvar_conta(&provedor, &rotulo, &token, None) {
                Ok(conta) => {
                    enviar(Evento::Aviso(Aviso {
                        ok: true,
                        texto: format!("Conta \"{}\" conectada.", conta.rotulo),
                        limpar: true,
                        ocupado: false,
                    }));
                    recarregar(&armazem, &enviar);
                }
                Err(e) => enviar(aviso(false, e)),
            },
            Comando::Remover(id) => {
                if let Err(e) = armazem.remover_conta(&id) {
                    enviar(aviso(false, e));
                }
                recarregar(&armazem, &enviar);
            }
            Comando::LoginGoogle { rotulo } => {
                enviar(Evento::Aviso(Aviso {
                    ok: true,
                    texto: "Abrindo o navegador… conclua o login por lá (até 5 min).".into(),
                    limpar: false,
                    ocupado: true,
                }));
                match armazem.login_antigravity(&rotulo, None) {
                    Ok(conta) => {
                        enviar(aviso(true, format!("Conta \"{}\" conectada.", conta.rotulo)));
                        recarregar(&armazem, &enviar);
                    }
                    Err(e) => enviar(aviso(false, e)),
                }
            }
            Comando::SalvarClienteGoogle { client_id, client_secret } => {
                match armazem.salvar_cliente_antigravity(&client_id, &client_secret) {
                    Ok(()) => {
                        enviar(Evento::ClienteGoogle(armazem.cliente_antigravity()));
                        enviar(Evento::Aviso(Aviso {
                            ok: true,
                            texto: "Cliente OAuth salvo. Agora clique em \"Entrar com Google\".".into(),
                            limpar: true,
                            ocupado: false,
                        }));
                    }
                    Err(e) => enviar(aviso(false, e)),
                }
            }
            Comando::RemoverClienteGoogle => {
                if let Err(e) = armazem.remover_cliente_antigravity() {
                    enviar(aviso(false, e));
                }
                enviar(Evento::ClienteGoogle(armazem.cliente_antigravity()));
            }
        }
    }
}

fn recarregar(armazem: &Armazem, enviar: &impl Fn(Evento)) {
    let contas = match armazem.contas() {
        Ok(c) => c,
        Err(e) => return enviar(aviso(false, e)),
    };
    enviar(Evento::Contas(contas.clone()));
    for conta in contas {
        enviar(Evento::Carregando(conta.id.clone()));
        let resultado = armazem.uso(&conta);
        enviar(Evento::Uso { id: conta.id, resultado, em: agora_ms() });
    }
}

fn resumo(janelas: &[JanelaUso]) -> String {
    janelas
        .iter()
        .filter_map(|j| j.utilizacao.map(|u| format!("{}: {:.0}%", j.rotulo, u * 100.0)))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn editar(id: &str, f: impl FnOnce(&mut ContaUi)) {
    CONTAS.with_borrow_mut(|lista| {
        if let Some(c) = lista.iter_mut().find(|c| c.conta.id == id) {
            f(c);
        }
    });
}

fn aplicar(ui: &AppWindow, evento: Evento) {
    match evento {
        Evento::Contas(contas) => CONTAS.with_borrow_mut(|lista| {
            let antigas = std::mem::take(lista);
            *lista = contas
                .into_iter()
                .map(|conta| match antigas.iter().find(|a| a.conta.id == conta.id) {
                    Some(a) => ContaUi { conta, ..a.clone() },
                    None => ContaUi { conta, janelas: Vec::new(), erro: None, carregando: true, checado_em: None },
                })
                .collect();
        }),
        Evento::Carregando(id) => editar(&id, |c| c.carregando = true),
        Evento::Uso { id, resultado, em } => editar(&id, |c| {
            c.carregando = false;
            c.checado_em = Some(em);
            match resultado {
                Ok(janelas) => {
                    c.janelas = janelas;
                    c.erro = None;
                }
                // Mantém as últimas janelas conhecidas e mostra o erro junto.
                Err(e) => c.erro = Some(e),
            }
        }),
        Evento::Aviso(a) => {
            ui.set_ia_aviso(a.texto.into());
            ui.set_ia_aviso_ok(a.ok);
            ui.set_ia_ocupado(a.ocupado);
            if a.limpar {
                ui.set_ia_form_token(SharedString::new());
                ui.set_ia_form_client_secret(SharedString::new());
            }
        }
        Evento::ClienteGoogle(cliente) => ui.set_ia_cliente_google(cliente.unwrap_or_default().into()),
    }
    atualizar_modelo();
}

/// Contas no formato da página "Minhas IAs" do display.
pub fn contas_display() -> Vec<open_turzx_core::ContaIa> {
    let agora = agora_ms();
    CONTAS.with_borrow(|lista| {
        lista
            .iter()
            .map(|c| {
                let mut janelas: Vec<open_turzx_core::JanelaIa> = c
                    .janelas
                    .iter()
                    .map(|j| open_turzx_core::JanelaIa {
                        rotulo: j.rotulo.clone(),
                        fracao: j.utilizacao.map(|u| u as f32),
                        reseta: texto_reset(j.reseta_em, agora),
                    })
                    .collect();
                if janelas.is_empty() {
                    let estado = if c.carregando { "consultando…".to_string() } else { c.erro.clone().unwrap_or_default() };
                    janelas.push(open_turzx_core::JanelaIa { rotulo: "Sem dados".into(), fracao: None, reseta: estado });
                }
                let (marca, sigla) = match c.conta.provedor.as_str() {
                    "claude" => (open_turzx_core::Rgb(0xd9, 0x77, 0x57), "C"),
                    "antigravity" => (open_turzx_core::Rgb(0x4f, 0x8d, 0xf7), "A"),
                    _ => (open_turzx_core::Rgb(0x8a, 0x93, 0xa6), "?"),
                };
                open_turzx_core::ContaIa {
                    marca,
                    sigla: sigla.into(),
                    nome: c.conta.rotulo.clone(),
                    provedor: provedor(&c.conta.provedor).map(|p| p.rotulo).unwrap_or(c.conta.provedor.as_str()).to_string(),
                    janelas,
                }
            })
            .collect()
    })
}

/// Reconstrói as linhas visíveis. Chamado a cada evento e a cada segundo (contagem regressiva).
pub fn atualizar_modelo() {
    let agora = agora_ms();
    let linhas: Vec<IaConta> = CONTAS.with_borrow(|lista| lista.iter().map(|c| linha(c, agora)).collect());
    MODELO.with(|modelo| {
        if modelo.row_count() == linhas.len() {
            for (i, l) in linhas.into_iter().enumerate() {
                modelo.set_row_data(i, l);
            }
        } else {
            modelo.set_vec(linhas);
        }
    });
}

fn linha(c: &ContaUi, agora: i64) -> IaConta {
    let janelas: Vec<IaJanela> = c
        .janelas
        .iter()
        .map(|j| IaJanela {
            rotulo: j.rotulo.as_str().into(),
            pct: j.utilizacao.unwrap_or(0.0) as f32,
            tem_dado: j.utilizacao.is_some(),
            reseta: texto_reset(j.reseta_em, agora).into(),
        })
        .collect();
    IaConta {
        id: c.conta.id.as_str().into(),
        nome: c.conta.rotulo.as_str().into(),
        provedor: provedor(&c.conta.provedor).map(|p| p.rotulo).unwrap_or(c.conta.provedor.as_str()).into(),
        provedor_id: c.conta.provedor.as_str().into(),
        janelas: ModelRc::new(VecModel::from(janelas)),
        erro: c.erro.clone().unwrap_or_default().into(),
        carregando: c.carregando,
        checado: c.checado_em.map(|t| texto_checado(t, agora)).unwrap_or_default().into(),
    }
}

/// "reseta em 2h13 · 14:30" (ou "3d 4h · 01/12 09:00" para janelas longas).
fn texto_reset(reseta_em: Option<i64>, agora: i64) -> String {
    let Some(ms) = reseta_em else { return String::new() };
    let falta = (ms - agora) / 1000;
    if falta <= 0 {
        return "reiniciando…".into();
    }
    let (d, h, m) = (falta / 86_400, falta % 86_400 / 3_600, falta % 3_600 / 60);
    let resto = if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h{m:02}")
    } else {
        format!("{} min", m.max(1))
    };
    let quando = chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format(if d > 0 { "%d/%m %H:%M" } else { "%H:%M" }).to_string())
        .unwrap_or_default();
    format!("reseta em {resto} · {quando}")
}

fn texto_checado(em: i64, agora: i64) -> String {
    match (agora - em) / 60_000 {
        0 => "atualizado agora".into(),
        m => format!("atualizado há {m} min"),
    }
}

fn preencher_demo() {
    let agora = agora_ms();
    let conta = |id: &str, provedor: &str, rotulo: &str| Conta {
        id: id.into(),
        provedor: provedor.into(),
        rotulo: rotulo.into(),
        plano_usd_mensal: None,
    };
    let janela = |rotulo: &str, u: f64, min: i64| JanelaUso {
        rotulo: rotulo.into(),
        utilizacao: Some(u),
        reseta_em: Some(agora + min * 60_000),
    };
    CONTAS.with_borrow_mut(|lista| {
        *lista = vec![
            ContaUi {
                conta: conta("demo-1", "claude", "Pessoal"),
                janelas: vec![janela("Janela de 5 horas", 0.62, 133), janela("Janela de 7 dias", 0.81, 4 * 1440 + 300)],
                erro: None,
                carregando: false,
                checado_em: Some(agora - 120_000),
            },
            ContaUi {
                conta: conta("demo-2", "antigravity", "Trabalho"),
                janelas: vec![janela("Janela de 5 horas", 0.93, 47)],
                erro: None,
                carregando: false,
                checado_em: Some(agora),
            },
        ];
    });
    atualizar_modelo();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contagem_regressiva() {
        let agora = 1_000_000_000_000;
        assert_eq!(texto_reset(None, agora), "");
        assert_eq!(texto_reset(Some(agora - 1), agora), "reiniciando…");
        assert!(texto_reset(Some(agora + (2 * 3600 + 13 * 60) * 1000), agora).starts_with("reseta em 2h13 · "));
        assert!(texto_reset(Some(agora + 30_000), agora).starts_with("reseta em 1 min"));
        assert!(texto_reset(Some(agora + (3 * 86_400 + 4 * 3600) * 1000), agora).starts_with("reseta em 3d 4h · "));
    }
}
