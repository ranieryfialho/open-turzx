//! Interface do open-turzx.
//!
//! Lê os sensores a cada segundo, desenha o painel com o compositor
//! (`open-turzx-core`) e manda o mesmo quadro para o preview e para o display.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use amostras::Leitor;
use temas::ThemeDef;
use open_turzx_core::{render_pagina, Indicador, Pagina, Readings, Rgb};
use open_turzx_display::Orientacao;
use slint::{Color, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel};

slint::include_modules!();

mod amostras;
mod bandeja;
mod display;
mod editor;
mod fps;
mod ia;
mod inicializacao;
mod instancia;
mod perifericos;
mod preferencias;
mod temas;

fn to_color(c: Rgb) -> Color {
    Color::from_rgb_u8(c.0, c.1, c.2)
}

/// Comandos SVG da linha e da área (viewbox 100 × 30).
fn spark_paths(series: &[f32]) -> (String, String) {
    let n = series.len().max(2) - 1;
    let mut line = String::new();
    for (i, v) in series.iter().enumerate() {
        let x = i as f32 * 100.0 / n as f32;
        let y = 29.0 - v.clamp(0.0, 1.0) * 27.0;
        line.push_str(&format!("{} {x:.2} {y:.2} ", if i == 0 { "M" } else { "L" }));
    }
    let area = format!("{line}L 100 30 L 0 30 Z");
    (line, area)
}

fn sensor_cards(leitor: &Leitor, accents: [Rgb; 3]) -> Vec<SensorData> {
    leitor
        .cartoes()
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let (spark, area) = spark_paths(&leitor.serie(i));
            SensorData {
                label: c.rotulo.into(),
                value: c.valor.into(),
                unit: c.unidade.into(),
                detail: c.detalhe.into(),
                percent: c.fracao,
                accent: to_color(accents[i % 3]),
                spark: spark.into(),
                area: area.into(),
            }
        })
        .collect()
}

/// Páginas do display, na ordem da rotação.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PaginaDisplay {
    Sistema,
    Ias,
    Perifericos,
}

impl PaginaDisplay {
    fn de_nome(nome: &str) -> Option<Self> {
        [PaginaDisplay::Sistema, PaginaDisplay::Ias, PaginaDisplay::Perifericos].into_iter().find(|p| p.nome() == nome)
    }

    fn nome(self) -> &'static str {
        match self {
            PaginaDisplay::Sistema => "Sistema",
            PaginaDisplay::Ias => "Minhas IAs",
            PaginaDisplay::Perifericos => "Periféricos",
        }
    }
}

struct State {
    leitor: Leitor,
    pagina: PaginaDisplay,
    /// Tempo na página atual, para a rotação automática.
    segundos_na_pagina: u32,
    /// Troca pendente: +1 próxima, -1 anterior (setas ou rotação).
    passo_pagina: i32,
    theme: usize,
    landscape: bool,
    /// Display montado de cabeça para baixo (gira as duas orientações).
    girar: bool,
    display: display::Ponte,
    /// Tema em edição no Editor (vai para a prévia e o display enquanto a página está aberta).
    editor: Option<editor::Editor>,
    fps: fps::MonitorFps,
}

impl State {
    /// Orientação enviada ao aparelho. Na montagem padrão a paisagem do
    /// firmware que fica em pé é a "invertida" (testado no 3,5").
    fn orientacao(&self) -> Orientacao {
        match (self.landscape, self.girar) {
            (false, false) => Orientacao::Retrato,
            (false, true) => Orientacao::RetratoInvertido,
            (true, false) => Orientacao::PaisagemInvertida,
            (true, true) => Orientacao::Paisagem,
        }
    }
}

fn refresh(ui: &AppWindow, state: &mut State, themes: &[ThemeDef], sensors: &VecModel<SensorData>) {
    let palette = match (&state.editor, ui.get_page() == editor::PAGINA) {
        (Some(e), true) => &e.palette,
        _ => &themes[state.theme.min(themes.len() - 1)].palette,
    };

    let cards = sensor_cards(&state.leitor, palette.accents);
    if sensors.row_count() == cards.len() {
        for (i, card) in cards.into_iter().enumerate() {
            sensors.set_row_data(i, card);
        }
    } else {
        sensors.set_vec(cards);
    }

    let l = &state.leitor;
    let readings = Readings {
        cpu: l.fracao(0),
        gpu: l.fracao(1),
        ram: l.fracao(2),
        disk: l.fracao(4),
        net: l.fracao(5),
        history: l.serie(0),
        textos: l.textos_display(),
        fps: state.fps.fps(),
        frametimes: state.fps.serie(),
        sem_fps: state.fps.aviso_display(),
    };
    ui.set_fps_ativo(state.fps.ativo());
    ui.set_fps_status(state.fps.status().into());
    ui.set_fps_sem_jogo(state.fps.jogo_sem_mangohud().unwrap_or_default().into());
    // Páginas extras só entram na rotação quando ativadas e com algo para mostrar.
    let contas = ia::contas_display();
    let perifericos = perifericos::para_display();
    let mut disponiveis = vec![PaginaDisplay::Sistema];
    if ui.get_pagina_ia_ativa() && !contas.is_empty() {
        disponiveis.push(PaginaDisplay::Ias);
    }
    if ui.get_pagina_perifericos_ativa() && !perifericos.is_empty() {
        disponiveis.push(PaginaDisplay::Perifericos);
    }
    let mut indice = disponiveis.iter().position(|p| *p == state.pagina).unwrap_or(0);
    if state.passo_pagina != 0 {
        let n = disponiveis.len() as i32;
        indice = (indice as i32 + state.passo_pagina).rem_euclid(n) as usize;
        state.passo_pagina = 0;
        state.segundos_na_pagina = 0;
    }
    if std::env::var_os("OPEN_TURZX_DEBUG").is_some() && state.pagina != disponiveis[indice] {
        eprintln!("página: {:?} → {:?} (disponíveis: {disponiveis:?})", state.pagina, disponiveis[indice]);
    }
    state.pagina = disponiveis[indice];
    ui.set_display_pagina_nome(state.pagina.nome().into());
    ui.set_display_pagina_indice(indice as i32);
    ui.set_display_paginas_total(disponiveis.len() as i32);

    let pagina = match state.pagina {
        PaginaDisplay::Sistema => Pagina::Sistema(&readings),
        PaginaDisplay::Ias => Pagina::Ias(&contas),
        PaginaDisplay::Perifericos => Pagina::Perifericos(&perifericos),
    };
    let indicador = Indicador { atual: indice, total: disponiveis.len(), travado: ui.get_pagina_travada() };
    let frame = render_pagina(&pagina, palette, state.landscape, indicador);
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&frame.rgba, frame.width, frame.height);
    ui.set_preview(Image::from_rgba8(buffer));
    // O mesmo quadro do preview vai para o display físico.
    state.display.enviar(display::Pedido::Quadro { quadro: frame, orientacao: state.orientacao() });

    let ficha: Vec<InfoLinha> = state
        .leitor
        .ficha(open_turzx_sensors::Sensores::uptime())
        .into_iter()
        .map(|(rotulo, valor)| InfoLinha { rotulo: rotulo.into(), valor: valor.into() })
        .collect();
    ui.set_meu_computador(ModelRc::new(VecModel::from(ficha)));
    ui.set_versao(env!("CARGO_PKG_VERSION").into());

    let theme = ui.global::<Theme>();
    theme.set_accent(to_color(palette.accents[0]));
    theme.set_accent_2(to_color(palette.accents[1]));
}

/// Opções de linha de comando (por enquanto só para capturas de tela).
#[derive(Default)]
struct Options {
    snapshot: Option<std::path::PathBuf>,
    landscape: bool,
    theme: usize,
    page: i32,
    /// Dados fictícios de sensores, IAs e periféricos (capturas de tela, sem rede nem cofre).
    demo: bool,
    /// Não abre a porta serial do display.
    sem_display: bool,
    /// Começa minimizado (iniciado junto com o sistema).
    minimizado: bool,
}

fn parse_options() -> Options {
    let mut opts = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snapshot" => opts.snapshot = args.next().map(Into::into),
            "--paisagem" => opts.landscape = true,
            "--tema" => opts.theme = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--pagina" => opts.page = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--demo" | "--demo-ia" => opts.demo = true,
            "--sem-display" => opts.sem_display = true,
            inicializacao::ARG_MINIMIZADO => opts.minimizado = true,
            other => eprintln!("opção desconhecida ignorada: {other}"),
        }
    }
    opts
}

fn chips_temas(themes: &[ThemeDef]) -> ModelRc<ThemeInfo> {
    let chips: Vec<ThemeInfo> = themes
        .iter()
        .map(|t| ThemeInfo {
            name: t.name.as_str().into(),
            c1: to_color(t.palette.accents[0]),
            c2: to_color(t.palette.bg_bottom),
            c3: to_color(t.palette.accents[1]),
            personalizado: t.personalizado,
        })
        .collect();
    ModelRc::new(VecModel::from(chips))
}

fn preferencias_atuais(ui: &AppWindow, themes: &[ThemeDef]) -> preferencias::Preferencias {
    preferencias::Preferencias {
        tema: themes.get(ui.get_selected_theme().max(0) as usize).map(|t| t.name.to_string()).unwrap_or_default(),
        brilho: ui.get_brightness().round(),
        paisagem: ui.get_landscape(),
        girar: ui.get_girar_180(),
        pagina_ia: ui.get_pagina_ia_ativa(),
        pagina_perifericos: ui.get_pagina_perifericos_ativa(),
        rotacao_auto: ui.get_rotacao_auto(),
        rotacao_segundos: ui.get_rotacao_segundos(),
        travada: ui.get_pagina_travada(),
        pagina: ui.get_display_pagina_nome().to_string(),
        segundo_plano: ui.get_segundo_plano(),
    }
}

fn save_snapshot(ui: &AppWindow, path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let shot = ui.window().take_snapshot()?;
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, shot.width(), shot.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(shot.as_bytes())?;
    Ok(())
}

fn main() -> Result<(), slint::PlatformError> {
    let opts = parse_options();
    // Liga a janela ao dev.rafi.openturzx.desktop (ícone e nome na barra de tarefas no Wayland).
    let _ = slint::set_xdg_app_id("dev.rafi.openturzx");
    let ui = AppWindow::new()?;
    // Capturas de tela podem rodar junto com o app aberto.
    if opts.snapshot.is_none() {
        let fraca = ui.as_weak();
        let primeira = instancia::reivindicar(move || {
            let _ = fraca.upgrade_in_event_loop(|ui| bandeja::mostrar(&ui));
        });
        if !primeira {
            println!("open-turzx já está aberto; trazendo a janela para a frente.");
            return Ok(());
        }
    }

    // Capturas de tela e demonstração usam só as opções da linha de comando.
    let lembrar = opts.snapshot.is_none() && !opts.demo;
    let mut lista = temas::incluidos();
    if lembrar {
        lista.extend(temas::carregar_personalizados());
    }
    let themes = Rc::new(RefCell::new(lista));
    ui.set_themes(chips_temas(&themes.borrow()));

    let sensors = Rc::new(VecModel::<SensorData>::default());
    ui.set_sensors(ModelRc::from(sensors.clone()));

    let mut theme = opts.theme.min(themes.borrow().len() - 1);
    let mut landscape = opts.landscape;
    let mut girar = false;
    let mut pagina_inicial = PaginaDisplay::Sistema;
    if lembrar {
        let p = preferencias::Preferencias::carregar();
        if let Some(i) = themes.borrow().iter().position(|t| t.name == p.tema) {
            theme = i;
        }
        landscape |= p.paisagem;
        girar = p.girar;
        ui.set_brightness(p.brilho);
        ui.set_girar_180(p.girar);
        ui.set_pagina_ia_ativa(p.pagina_ia);
        ui.set_pagina_perifericos_ativa(p.pagina_perifericos);
        ui.set_rotacao_auto(p.rotacao_auto);
        ui.set_rotacao_segundos(p.rotacao_segundos);
        ui.set_pagina_travada(p.travada);
        ui.set_segundo_plano(p.segundo_plano);
        pagina_inicial = PaginaDisplay::de_nome(&p.pagina).unwrap_or(PaginaDisplay::Sistema);
    }
    ui.set_selected_theme(theme as i32);
    ui.set_landscape(landscape);
    ui.set_page(opts.page);
    ia::conectar(&ui, opts.demo);
    perifericos::conectar(&ui, opts.demo);
    // Capturas de tela nunca mexem no hardware.
    let ponte = if opts.snapshot.is_some() || opts.sem_display {
        if opts.demo {
            ui.set_connected(true);
            ui.set_device_label("Turing 3,5 pol. · /dev/ttyACM0".into());
        }
        display::Ponte::desligada()
    } else {
        display::iniciar(&ui, ui.get_brightness().round() as u8)
    };
    let state = Rc::new(RefCell::new(State {
        leitor: if opts.demo { Leitor::simulado() } else { Leitor::real() },
        pagina: pagina_inicial,
        segundos_na_pagina: 0,
        passo_pagina: 0,
        theme, landscape, girar, display: ponte, editor: None, fps: fps::MonitorFps::new(opts.demo) }));
    refresh(&ui, &mut state.borrow_mut(), &themes.borrow(), &sensors);

    let captura = opts.snapshot.is_some();
    if let Some(path) = opts.snapshot {
        let ui = ui.as_weak();
        // Espera a janela aparecer e as animações iniciais terminarem.
        Timer::single_shot(Duration::from_millis(1500), move || {
            if let Some(ui) = ui.upgrade() {
                match save_snapshot(&ui, &path) {
                    Ok(()) => println!("captura salva em {}", path.display()),
                    Err(e) => eprintln!("falha ao salvar a captura: {e}"),
                }
            }
            let _ = slint::quit_event_loop();
        });
    }

    let redraw: Rc<dyn Fn(bool)> = {
        let ui = ui.as_weak();
        let (state, themes) = (state.clone(), themes.clone());
        Rc::new(move |advance: bool| {
            if let Some(ui) = ui.upgrade() {
                let mut s = state.borrow_mut();
                if advance {
                    s.leitor.avancar();
                    s.fps.avancar();
                    if ui.get_rotacao_auto() && !ui.get_pagina_travada() {
                        s.segundos_na_pagina += 1;
                        if s.segundos_na_pagina >= ui.get_rotacao_segundos().max(1) as u32 {
                            s.passo_pagina = 1;
                        }
                    }
                }
                refresh(&ui, &mut s, &themes.borrow(), &sensors);
            }
        })
    };

    ui.on_theme_selected({
        let (state, redraw) = (state.clone(), redraw.clone());
        move |i| {
            let mut s = state.borrow_mut();
            s.theme = i.max(0) as usize;
            // O Editor recomeça do tema escolhido na próxima vez que abrir.
            s.editor = None;
            drop(s);
            redraw(false);
        }
    });
    ui.on_orientation_changed({
        let (state, redraw) = (state.clone(), redraw.clone());
        move |landscape| {
            state.borrow_mut().landscape = landscape;
            redraw(false);
        }
    });
    let trocar_pagina = {
        let (state, redraw) = (state.clone(), redraw.clone());
        Rc::new(move |passo: i32| {
            state.borrow_mut().passo_pagina = passo;
            redraw(false);
        })
    };
    ui.on_display_pagina_anterior({
        let trocar = trocar_pagina.clone();
        move || trocar(-1)
    });
    ui.on_display_pagina_proxima(move || trocar_pagina(1));
    ui.on_config_display_mudou({
        let redraw = redraw.clone();
        move || redraw(false)
    });
    ui.on_girar_mudou({
        let (state, redraw) = (state.clone(), redraw.clone());
        move |girar| {
            state.borrow_mut().girar = girar;
            redraw(false);
        }
    });
    editor::conectar(&ui, &state, &themes, &redraw);
    if lembrar {
        inicializacao::atualizar_se_ativo();
        ui.set_iniciar_com_sistema(inicializacao::ativo());
    }
    ui.set_fps_comando(open_turzx_sensors::jogos::COMANDO.into());
    ui.set_fps_mangohud_instalado(open_turzx_sensors::jogos::mangohud_instalado());
    ui.on_fps_mudou({
        let (ui, state, redraw) = (ui.as_weak(), state.clone(), redraw.clone());
        move |ligar| {
            let Some(ui) = ui.upgrade() else { return };
            match open_turzx_sensors::fps::configurar(ligar) {
                Ok(()) => ui.set_fps_aviso("".into()),
                Err(e) => ui.set_fps_aviso(format!("Não foi possível alterar o MangoHud.conf: {e}").into()),
            }
            state.borrow_mut().fps.recarregar();
            redraw(false);
        }
    });
    ui.on_iniciar_com_sistema_mudou({
        let ui = ui.as_weak();
        move |ligar| {
            let Some(ui) = ui.upgrade() else { return };
            match inicializacao::definir(ligar) {
                Ok(()) => ui.set_inicializacao_aviso("".into()),
                Err(e) => {
                    ui.set_iniciar_com_sistema(inicializacao::ativo());
                    ui.set_inicializacao_aviso(format!("Não foi possível alterar: {e}").into());
                }
            }
        }
    });
    if opts.page == editor::PAGINA {
        editor::abrir(&ui, &mut state.borrow_mut(), &themes.borrow());
        redraw(false);
    }
    ui.on_brightness_changed({
        let state = state.clone();
        move |v| state.borrow().display.enviar(display::Pedido::Brilho(v.round().clamp(0.0, 100.0) as u8))
    });

    // Capturas de tela não criam ícone na bandeja.
    let controle = (!captura).then(|| bandeja::Controle::new(&ui));
    if let Some(c) = &controle {
        c.atualizar();
    }

    // Grava as preferências quando alguma muda (conferido junto com o redesenho).
    let salvas = Rc::new(RefCell::new(lembrar.then(|| preferencias_atuais(&ui, &themes.borrow()))));
    let salvar: Rc<dyn Fn()> = {
        let (ui, themes) = (ui.as_weak(), themes.clone());
        Rc::new(move || {
            if let (Some(anteriores), Some(ui)) = (salvas.borrow_mut().as_mut(), ui.upgrade()) {
                let atuais = preferencias_atuais(&ui, &themes.borrow());
                if atuais != *anteriores {
                    if let Err(e) = atuais.salvar() {
                        eprintln!("não foi possível salvar as preferências: {e}");
                    }
                    *anteriores = atuais;
                }
            }
        })
    };

    // Iniciado com o sistema: fica escondido se a bandeja aparecer; sem ela, minimizado.
    let mut esperando_bandeja = 0u32;
    if !opts.minimizado || controle.is_none() {
        ui.show()?;
    } else if controle.as_ref().is_some_and(|c| !c.ativa()) {
        esperando_bandeja = 15;
    }

    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(1000), {
        let (ui, controle, salvar) = (ui.as_weak(), controle.clone(), salvar.clone());
        move || {
            redraw(true);
            ia::atualizar_modelo();
            if let Some(c) = &controle {
                c.atualizar();
                if esperando_bandeja > 0 {
                    esperando_bandeja -= 1;
                    if c.ativa() {
                        esperando_bandeja = 0;
                    } else if esperando_bandeja == 0 {
                        if let Some(ui) = ui.upgrade() {
                            let _ = ui.show();
                            ui.window().set_minimized(true);
                        }
                    }
                }
            }
            salvar();
        }
    });

    // O laço continua mesmo sem janela visível; sai pelo "Sair" (ou fechando, se o
    // segundo plano estiver desligado).
    slint::run_event_loop_until_quit()?;
    salvar();
    Ok(())
}
