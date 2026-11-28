//! Editor de temas: edita uma cópia da paleta, mostrada ao vivo na prévia e
//! no display enquanto a página está aberta, e grava como tema personalizado.

use std::cell::RefCell;
use std::rc::Rc;

use open_turzx_core::Palette;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::temas::{self, ThemeDef};
use crate::{chips_temas, to_color, AppWindow, EditorCor, State};

/// Índice da página "Editor" na barra lateral.
pub const PAGINA: i32 = 3;

pub struct Editor {
    pub palette: Palette,
    /// Índice do tema personalizado em edição; `None` = rascunho a partir de um tema incluído.
    origem: Option<usize>,
    slot: usize,
}

/// Começa a editar o tema selecionado (ou mantém o rascunho já aberto).
pub fn abrir(ui: &AppWindow, state: &mut State, themes: &[ThemeDef]) {
    if state.editor.is_none() {
        recomecar(ui, state, themes);
    }
}

fn recomecar(ui: &AppWindow, state: &mut State, themes: &[ThemeDef]) {
    let i = state.theme.min(themes.len() - 1);
    let t = &themes[i];
    state.editor = Some(Editor { palette: t.palette, origem: t.personalizado.then_some(i), slot: 3 });
    ui.set_editor_nome(if t.personalizado { t.name.as_str().into() } else { format!("{} (cópia)", t.name).into() });
    ui.set_editor_aviso("".into());
    sincronizar(ui, state.editor.as_ref().unwrap(), true);
}

/// Copia o rascunho para a interface. `hsv`: também reposiciona os controles
/// deslizantes (não durante o arraste, para não brigar com o mouse).
fn sincronizar(ui: &AppWindow, e: &Editor, hsv: bool) {
    let cores: Vec<EditorCor> = temas::CORES
        .iter()
        .enumerate()
        .map(|(i, (_, rotulo))| {
            let c = temas::cor(&e.palette, i);
            EditorCor { rotulo: (*rotulo).into(), hex: temas::hex(c).into(), cor: to_color(c) }
        })
        .collect();
    ui.set_editor_cores(ModelRc::new(VecModel::from(cores)));
    ui.set_editor_slot(e.slot as i32);
    let atual = temas::cor(&e.palette, e.slot);
    ui.set_editor_hex(temas::hex(atual).into());
    if hsv {
        let (h, s, v) = temas::para_hsv(atual);
        ui.set_editor_h(h);
        ui.set_editor_s(s);
        ui.set_editor_v(v);
    }
    ui.set_editor_personalizado(e.origem.is_some());
}

pub fn conectar(ui: &AppWindow, state: &Rc<RefCell<State>>, themes: &Rc<RefCell<Vec<ThemeDef>>>, redraw: &Rc<dyn Fn(bool)>) {
    // Cada ação recebe a interface, o estado e a lista de temas já emprestados.
    type Acao = dyn Fn(&AppWindow, &mut State, &mut Vec<ThemeDef>);
    let ligar = |acao: Box<Acao>| {
        let (ui, state, themes, redraw) = (ui.as_weak(), state.clone(), themes.clone(), redraw.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                acao(&ui, &mut state.borrow_mut(), &mut themes.borrow_mut());
                redraw(false);
            }
        }
    };

    ui.on_pagina_mudou(ligar(Box::new(|ui, state, themes| {
        if ui.get_page() == PAGINA {
            abrir(ui, state, themes);
        }
    })));

    ui.on_editor_descartar(ligar(Box::new(|ui, state, themes| recomecar(ui, state, themes))));

    ui.on_editor_hsv(ligar(Box::new(|ui, state, _| {
        if let Some(e) = state.editor.as_mut() {
            let c = temas::de_hsv(ui.get_editor_h(), ui.get_editor_s(), ui.get_editor_v());
            temas::definir_cor(&mut e.palette, e.slot, c);
            sincronizar(ui, e, false);
        }
    })));

    ui.on_editor_aplicar_hex(ligar(Box::new(|ui, state, _| {
        let Some(e) = state.editor.as_mut() else { return };
        match temas::de_hex(&ui.get_editor_hex()) {
            Some(c) => {
                temas::definir_cor(&mut e.palette, e.slot, c);
                ui.set_editor_aviso("".into());
                sincronizar(ui, e, true);
            }
            None => ui.set_editor_aviso("Cor inválida: use o formato #rrggbb.".into()),
        }
    })));

    // Slots e amostras chegam com argumento; não cabem no `ligar` acima.
    ui.on_editor_escolher({
        let (ui_fraco, state) = (ui.as_weak(), state.clone());
        move |slot| {
            let Some(ui) = ui_fraco.upgrade() else { return };
            if let Some(e) = state.borrow_mut().editor.as_mut() {
                e.slot = (slot.max(0) as usize).min(temas::CORES.len() - 1);
                sincronizar(&ui, e, true);
            }
        }
    });
    ui.on_editor_amostra({
        let (ui_fraco, state, redraw) = (ui.as_weak(), state.clone(), redraw.clone());
        move |cor| {
            let Some(ui) = ui_fraco.upgrade() else { return };
            if let Some(e) = state.borrow_mut().editor.as_mut() {
                let c = open_turzx_core::Rgb(cor.red(), cor.green(), cor.blue());
                temas::definir_cor(&mut e.palette, e.slot, c);
                sincronizar(&ui, e, true);
            }
            redraw(false);
        }
    });

    ui.on_editor_salvar_novo(ligar(Box::new(|ui, state, themes| {
        let Some(e) = state.editor.as_mut() else { return };
        let nome = temas::nome_livre(&ui.get_editor_nome(), themes);
        let tema = ThemeDef { name: nome.clone(), palette: e.palette, personalizado: true };
        if let Err(err) = temas::salvar(&tema) {
            ui.set_editor_aviso(format!("Não foi possível salvar: {err}").into());
            return;
        }
        themes.push(tema);
        let i = themes.len() - 1;
        e.origem = Some(i);
        state.theme = i;
        ui.set_selected_theme(i as i32);
        ui.set_themes(chips_temas(themes));
        ui.set_editor_nome(nome.as_str().into());
        ui.set_editor_aviso(format!("Tema “{nome}” salvo e aplicado.").into());
        sincronizar(ui, state.editor.as_ref().unwrap(), false);
    })));

    ui.on_editor_salvar(ligar(Box::new(|ui, state, themes| {
        let Some(e) = state.editor.as_mut() else { return };
        let Some(i) = e.origem else { return };
        let antigo = themes[i].name.clone();
        let pedido = ui.get_editor_nome().trim().to_string();
        // Renomear: o nome novo não pode colidir com outro tema.
        let outros: Vec<ThemeDef> = themes.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| t.clone()).collect();
        let nome = if pedido.is_empty() { antigo.clone() } else { temas::nome_livre(&pedido, &outros) };
        let tema = ThemeDef { name: nome.clone(), palette: e.palette, personalizado: true };
        let gravou = temas::salvar(&tema).and_then(|_| if nome != antigo { temas::excluir(&antigo) } else { Ok(()) });
        if let Err(err) = gravou {
            ui.set_editor_aviso(format!("Não foi possível salvar: {err}").into());
            return;
        }
        themes[i] = tema;
        state.theme = i;
        ui.set_selected_theme(i as i32);
        ui.set_themes(chips_temas(themes));
        ui.set_editor_nome(nome.as_str().into());
        ui.set_editor_aviso(format!("Tema “{nome}” atualizado.").into());
    })));

    ui.on_editor_excluir(ligar(Box::new(|ui, state, themes| {
        let Some(i) = state.editor.as_ref().and_then(|e| e.origem) else { return };
        let nome = themes[i].name.clone();
        if let Err(err) = temas::excluir(&nome) {
            ui.set_editor_aviso(format!("Não foi possível excluir: {err}").into());
            return;
        }
        themes.remove(i);
        state.theme = 0;
        ui.set_selected_theme(0);
        ui.set_themes(chips_temas(themes));
        recomecar(ui, state, themes);
        ui.set_editor_aviso(format!("Tema “{nome}” excluído.").into());
    })));
}
