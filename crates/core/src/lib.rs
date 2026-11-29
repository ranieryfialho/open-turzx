//! Núcleo do open-turzx.
//!
//! Sem I/O: recebe leituras normalizadas e uma paleta e devolve o framebuffer
//! que vai para o display (e para o preview da interface).

use std::f32::consts::TAU;
use std::sync::OnceLock;

use fontdue::{Font, FontSettings};

/// Resolução nativa do display de 3,5" em retrato.
pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 480;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Leituras normalizadas em 0.0..=1.0.
#[derive(Clone, Debug, Default)]
pub struct Readings {
    pub cpu: f32,
    pub gpu: f32,
    pub ram: f32,
    pub disk: f32,
    pub net: f32,
    /// Histórico recente da CPU, do mais antigo para o mais novo.
    pub history: Vec<f32>,
    /// Valores já formatados para exibição (ex.: "62%", "14,5 GB").
    pub textos: Textos,
    /// FPS do jogo em execução: com ele, o rodapé mostra FPS e frame time no lugar da CPU.
    pub fps: Option<f32>,
    /// Frame time recente normalizado (0–1, pico = engasgo), do mais antigo para o mais novo.
    pub frametimes: Vec<f32>,
    /// Jogo aberto sem como medir o FPS: sem `fps`, o rodapé explica o que fazer.
    pub sem_fps: Option<SemFps>,
}

/// Aviso do rodapé quando há um jogo aberto e nenhum FPS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SemFps {
    pub titulo: String,
    pub instrucao: String,
    /// Comando a destacar (vazio = nenhum).
    pub comando: String,
}

/// Textos mostrados no display. Quem chama formata (idioma, unidades).
#[derive(Clone, Debug, Default)]
pub struct Textos {
    pub cpu: String,
    /// Linha extra dentro do anel da CPU (ex.: temperatura).
    pub cpu_extra: String,
    pub gpu: String,
    /// Linha extra dentro do anel da GPU (ex.: temperatura).
    pub gpu_extra: String,
    pub ram: String,
    pub disk: String,
    pub net: String,
    /// Rótulos sob os valores dos anéis (ex.: "Ryzen 7 3700X"). Vazio = "CPU"/"GPU"/"RAM".
    pub rotulo_cpu: String,
    pub rotulo_gpu: String,
    pub rotulo_ram: String,
    /// Rótulos das barras (ex.: "Disco · NVMe"). Vazio = "Disco"/"Rede".
    pub rotulo_disco: String,
    pub rotulo_rede: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg_top: Rgb,
    pub bg_bottom: Rgb,
    pub track: Rgb,
    pub accents: [Rgb; 3],
    pub text: Rgb,
    pub text_dim: Rgb,
}

/// Uma janela de limite de uma conta de IA, pronta para exibir.
#[derive(Clone, Debug, Default)]
pub struct JanelaIa {
    pub rotulo: String,
    /// Fração usada (0..1); `None` quando o provedor não informou.
    pub fracao: Option<f32>,
    /// Ex.: "reseta em 2h13 · 14:30".
    pub reseta: String,
}

#[derive(Clone, Debug, Default)]
pub struct ContaIa {
    pub nome: String,
    pub provedor: String,
    /// Cor e letra do selo do provedor.
    pub marca: Rgb,
    pub sigla: String,
    pub janelas: Vec<JanelaIa>,
}

#[derive(Clone, Debug, Default)]
pub struct Periferico {
    pub nome: String,
    /// Ex.: "Mouse · Receptor USB · carregando".
    pub detalhe: String,
    /// `None`: ligado, mas sem informação de bateria.
    pub percentual: Option<u8>,
    pub carregando: bool,
}

/// Bolinhas de paginação no rodapé (só aparecem com mais de uma página).
#[derive(Clone, Copy, Debug, Default)]
pub struct Indicador {
    pub atual: usize,
    pub total: usize,
    /// Rotação travada na página atual (mostra um cadeado ao lado das bolinhas).
    pub travado: bool,
}

pub enum Pagina<'a> {
    Sistema(&'a Readings),
    Ias(&'a [ContaIa]),
    Perifericos(&'a [Periferico]),
}

const VERMELHO: Rgb = Rgb(239, 68, 68);
const AMBAR: Rgb = Rgb(245, 158, 11);
const VERDE: Rgb = Rgb(34, 197, 94);

/// Compõe uma página do display com o indicador de paginação.
pub fn render_pagina(pagina: &Pagina, palette: &Palette, landscape: bool, indicador: Indicador) -> Frame {
    let mut frame = match pagina {
        Pagina::Sistema(r) => render(r, palette, landscape),
        Pagina::Ias(contas) => render_ias(contas, palette, landscape),
        Pagina::Perifericos(lista) => render_perifericos(lista, palette, landscape),
    };
    frame.indicador(indicador, palette);
    frame
}

/// Distribui blocos de altura variável em colunas (1 em retrato, 2 em paisagem).
/// Cada bloco vai para a coluna mais vazia, para as colunas ficarem equilibradas.
struct Fluxo {
    x0: f32,
    largura: f32,
    espaco: f32,
    ys: Vec<f32>,
    y_max: f32,
}

impl Fluxo {
    fn novo(w: u32, h: u32, landscape: bool) -> Self {
        let (colunas, margem, espaco) = if landscape { (2, 20.0, 20.0) } else { (1, 22.0, 0.0) };
        Self::com_colunas(w, h, colunas, margem, espaco)
    }

    fn com_colunas(w: u32, h: u32, colunas: usize, margem: f32, espaco: f32) -> Self {
        let largura = (w as f32 - 2.0 * margem - espaco * (colunas as f32 - 1.0)) / colunas as f32;
        Fluxo { x0: margem, largura, espaco, ys: vec![58.0; colunas], y_max: h as f32 - 18.0 }
    }

    /// Posição (x, y) para um bloco de `altura`; `None` quando acabou o espaço.
    fn reservar(&mut self, altura: f32) -> Option<(f32, f32)> {
        let (coluna, y) = self
            .ys
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, y)| y + altura <= self.y_max)
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        self.ys[coluna] = y + altura;
        Some((self.x0 + coluna as f32 * (self.largura + self.espaco), y))
    }
}

fn fundo_com_titulo(palette: &Palette, landscape: bool, titulo: &str) -> Frame {
    let (w, h) = if landscape { (HEIGHT, WIDTH) } else { (WIDTH, HEIGHT) };
    let mut frame = Frame::new(w, h);
    frame.vertical_gradient(palette.bg_top, palette.bg_bottom);
    let margem = if landscape { 20.0 } else { 22.0 };
    frame.texto(titulo, &fontes().negrito, 20.0, margem, 36.0, palette.text, Alinhamento::Esquerda);
    frame
}

fn cor_uso(fracao: f32, acento: Rgb) -> Rgb {
    if fracao >= 0.9 {
        VERMELHO
    } else if fracao >= 0.75 {
        AMBAR
    } else {
        acento
    }
}

/// Fundo dos cartões: um tom acima do fundo da página.
fn cor_cartao(palette: &Palette) -> (Rgb, f32) {
    (palette.track, 0.55)
}

/// Encurta rótulos de janela para caber ao lado do medidor ("Janela de 5 horas" → "5 horas").
fn rotulo_janela(rotulo: &str) -> &str {
    rotulo.strip_prefix("Janela de ").unwrap_or(rotulo)
}

/// Como os cartões de "Minhas IAs" são desenhados, do mais folgado ao mais denso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EstiloIa {
    /// Medidores grandes: uma coluna em retrato, duas em paisagem.
    Aneis,
    /// Paisagem com três contas: uma coluna estreita para cada.
    Colunas,
    /// Barras compactas, para quando há contas demais para os medidores.
    Barras,
}

#[derive(Clone, Copy, Debug)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Altura do cabeçalho e de cada janela nos estilos com medidor circular.
const IA_CABECALHO: f32 = 46.0;
const IA_LINHA: f32 = 70.0;
const IA_LINHA_COLUNA: f32 = 84.0;
/// Idem no estilo de barras.
const IA_CABECALHO_BARRAS: f32 = 34.0;
const IA_LINHA_BARRAS: f32 = 35.0;

/// Escolhe o estilo mais folgado em que todas as contas cabem. Devolve a área
/// das contas que couberam, na ordem recebida.
fn distribuir_ias(contas: &[ContaIa], w: u32, h: u32, landscape: bool) -> (EstiloIa, Vec<Area>) {
    let empilhar = |mut fluxo: Fluxo, altura: &dyn Fn(&ContaIa) -> f32, folga: f32| -> Vec<Area> {
        contas
            .iter()
            .map_while(|conta| {
                let alt = altura(conta);
                let (x, y) = fluxo.reservar(alt + folga)?;
                Some(Area { x, y, w: fluxo.largura, h: alt })
            })
            .collect()
    };

    let aneis = empilhar(Fluxo::novo(w, h, landscape), &|c| IA_CABECALHO + c.janelas.len() as f32 * IA_LINHA + 6.0, 12.0);
    if aneis.len() == contas.len() {
        return (EstiloIa::Aneis, aneis);
    }

    let janelas = contas.iter().map(|c| c.janelas.len()).max().unwrap_or(0);
    if landscape && contas.len() == 3 && janelas <= 2 {
        let altura = IA_CABECALHO + janelas as f32 * IA_LINHA_COLUNA + 8.0;
        let colunas = empilhar(Fluxo::com_colunas(w, h, 3, 14.0, 8.0), &|_| altura, 0.0);
        return (EstiloIa::Colunas, colunas);
    }

    let barras = |colunas: usize| {
        let (margem, espaco) = if colunas == 1 { (22.0, 0.0) } else { (14.0, 8.0) };
        empilhar(
            Fluxo::com_colunas(w, h, colunas, margem, espaco),
            &|c| IA_CABECALHO_BARRAS + c.janelas.len() as f32 * IA_LINHA_BARRAS + 4.0,
            8.0,
        )
    };
    let (folgado, denso) = if landscape { (2, 3) } else { (1, 2) };
    let mut areas = barras(folgado);
    if areas.len() < contas.len() {
        areas = barras(denso);
    }
    (EstiloIa::Barras, areas)
}

/// Página "Minhas IAs": um cartão por conta, com o uso de cada janela de limite.
/// O desenho se adapta à quantidade de contas (ver [`distribuir_ias`]).
pub fn render_ias(contas: &[ContaIa], palette: &Palette, landscape: bool) -> Frame {
    let mut frame = fundo_com_titulo(palette, landscape, "Minhas IAs");
    let (estilo, areas) = distribuir_ias(contas, frame.width, frame.height, landscape);
    let (fundo, alfa) = cor_cartao(palette);
    for (conta, &area) in contas.iter().zip(&areas) {
        frame.rect_arredondado(area.x, area.y, area.w, area.h, 14.0, fundo, alfa);
        match estilo {
            EstiloIa::Aneis | EstiloIa::Colunas => frame.conta_aneis(conta, palette, area, estilo),
            EstiloIa::Barras => frame.conta_barras(conta, palette, area),
        }
    }
    frame.rodape_omitidos(contas.len() - areas.len(), palette);
    frame
}

impl Frame {
    /// Selo do provedor: um disco na cor da marca com a sigla.
    fn selo_ia(&mut self, conta: &ContaIa, cx: f32, cy: f32, raio: f32) {
        let px = raio + 1.0;
        self.capsule(cx, cy, cx, cy, raio, conta.marca, 1.0);
        self.texto(&conta.sigla, &fontes().negrito, px, cx, cy + px * 0.35, Rgb(255, 255, 255), Alinhamento::Centro);
    }

    /// Cartão com um medidor circular por janela e os textos ao lado.
    fn conta_aneis(&mut self, conta: &ContaIa, palette: &Palette, a: Area, estilo: EstiloIa) {
        let f = fontes();
        let estreito = estilo == EstiloIa::Colunas;
        // Cabeçalho: selo do provedor, nome da conta e provedor.
        let (selo_x, texto_x) = if estreito { (19.0, 36.0) } else { (26.0, 46.0) };
        let raio_selo = if estreito { 11.0 } else { 12.0 };
        self.selo_ia(conta, a.x + selo_x, a.y + 24.0, raio_selo);
        let largura = a.w - texto_x - if estreito { 4.0 } else { 12.0 };
        let nome = encurtar(&conta.nome, &f.negrito, 15.0, largura);
        self.texto(&nome, &f.negrito, 15.0, a.x + texto_x, a.y + 21.0, palette.text, Alinhamento::Esquerda);
        let provedor = encurtar(&conta.provedor, &f.medio, 11.0, largura);
        self.texto(&provedor, &f.medio, 11.0, a.x + texto_x, a.y + 36.0, palette.text_dim, Alinhamento::Esquerda);

        let (linha, recuo, r, espessura, vao) =
            if estreito { (IA_LINHA_COLUNA, 7.0, 23.0, 5.0, 7.0) } else { (IA_LINHA, 14.0, 29.0, 6.0, 14.0) };
        let (px_rotulo, px_reset) = if estreito { (12.5, 10.5) } else { (14.0, 11.0) };
        for (j, janela) in conta.janelas.iter().enumerate() {
            let topo = a.y + IA_CABECALHO + j as f32 * linha;
            let (gx, gy) = (a.x + recuo + r, topo + linha / 2.0 - if estreito { 0.0 } else { 2.0 });
            let cor = janela.fracao.map_or(palette.text_dim, |u| cor_uso(u, palette.accents[0]));
            self.ring(gx, gy, r, espessura, 1.0, palette.track);
            if let Some(u) = janela.fracao {
                self.ring(gx, gy, r, espessura, u, cor);
            }
            let pct = janela.fracao.map_or("—".to_string(), |u| format!("{:.0}%", u * 100.0));
            let px = caber(&pct, &f.negrito, 15.0, (r - espessura) * 2.0 * 0.86);
            self.texto(&pct, &f.negrito, px, gx, gy + px * 0.35, palette.text, Alinhamento::Centro);

            let tx = gx + r + vao;
            let largura = a.x + a.w - if estreito { 3.0 } else { 12.0 } - tx;
            // Na coluna estreita, "reseta" sai para o tempo caber inteiro.
            let reseta = if estreito { reset_curto(&janela.reseta) } else { &janela.reseta };
            let (linha1, linha2) = reseta.split_once(" · ").unwrap_or((reseta, ""));
            let rotulo = encurtar(rotulo_janela(&janela.rotulo), &f.negrito, px_rotulo, largura);
            self.texto(&rotulo, &f.negrito, px_rotulo, tx, gy - 6.0, palette.text, Alinhamento::Esquerda);
            self.texto(&encurtar(linha1, &f.medio, px_reset, largura), &f.medio, px_reset, tx, gy + 10.0, cor, Alinhamento::Esquerda);
            if !linha2.is_empty() {
                let linha2 = encurtar(linha2, &f.medio, px_reset, largura);
                self.texto(&linha2, &f.medio, px_reset, tx, gy + 24.0, palette.text_dim, Alinhamento::Esquerda);
            }
        }
    }

    /// Cartão compacto: uma barra por janela, com o percentual e o reset.
    fn conta_barras(&mut self, conta: &ContaIa, palette: &Palette, a: Area) {
        let f = fontes();
        // Sem a linha do provedor: o selo já o identifica pela cor e pela sigla.
        self.selo_ia(conta, a.x + 18.0, a.y + 18.0, 9.0);
        let nome = encurtar(&conta.nome, &f.negrito, 13.0, a.w - 42.0);
        self.texto(&nome, &f.negrito, 13.0, a.x + 33.0, a.y + 22.5, palette.text, Alinhamento::Esquerda);

        let (x, largura) = (a.x + 10.0, a.w - 20.0);
        for (j, janela) in conta.janelas.iter().enumerate() {
            let topo = a.y + IA_CABECALHO_BARRAS + j as f32 * IA_LINHA_BARRAS;
            let cor = janela.fracao.map_or(palette.text_dim, |u| cor_uso(u, palette.accents[0]));
            let pct = janela.fracao.map_or("—".to_string(), |u| format!("{:.0}%", u * 100.0));
            let sobra = largura - largura_texto(&pct, &f.negrito, 12.0) - 6.0;
            let rotulo = encurtar(rotulo_janela(&janela.rotulo), &f.medio, 11.0, sobra);
            self.texto(&rotulo, &f.medio, 11.0, x, topo + 9.0, palette.text, Alinhamento::Esquerda);
            self.texto(&pct, &f.negrito, 12.0, x + largura, topo + 9.0, cor, Alinhamento::Direita);
            self.rect_arredondado(x, topo + 13.0, largura, 5.0, 2.5, palette.track, 1.0);
            if let Some(u) = janela.fracao.filter(|u| *u > 0.0) {
                self.rect_arredondado(x, topo + 13.0, (largura * u.min(1.0)).max(5.0), 5.0, 2.5, cor, 1.0);
            }
            let reseta = encurtar(reset_curto(&janela.reseta), &f.medio, 10.0, largura);
            self.texto(&reseta, &f.medio, 10.0, x, topo + 28.0, palette.text_dim, Alinhamento::Esquerda);
        }
    }
}

/// "reseta em 2h13 · 14:30" → "em 2h13 · 14:30".
fn reset_curto(texto: &str) -> &str {
    texto.strip_prefix("reseta ").unwrap_or(texto)
}

/// Página "Periféricos": uma grade de baterias, preenchidas pelo nível.
pub fn render_perifericos(lista: &[Periferico], palette: &Palette, landscape: bool) -> Frame {
    let mut frame = fundo_com_titulo(palette, landscape, "Periféricos");
    let f = fontes();
    let (colunas, margem, espaco, altura) = if landscape { (3usize, 20.0, 12.0, 116.0) } else { (2usize, 22.0, 12.0, 116.0) };
    let largura = (frame.width as f32 - 2.0 * margem - espaco * (colunas as f32 - 1.0)) / colunas as f32;
    let linhas = ((frame.height as f32 - 18.0 - 58.0 + espaco) / (altura + espaco)).floor() as usize;
    let cabem = colunas * linhas.max(1);
    let (fundo, alfa) = cor_cartao(palette);
    for (i, p) in lista.iter().take(cabem).enumerate() {
        let x = margem + (i % colunas) as f32 * (largura + espaco);
        let y = 58.0 + (i / colunas) as f32 * (altura + espaco);
        frame.rect_arredondado(x, y, largura, altura, 14.0, fundo, alfa);
        let Some(percentual) = p.percentual else {
            // Sem bateria: um ponto de status no lugar da pilha (vazia pareceria 0%).
            let (cx, cy) = (x + largura / 2.0, y + 30.0);
            frame.rect_arredondado(cx - 17.0, cy - 17.0, 34.0, 34.0, 17.0, palette.accents[1], 0.18);
            frame.rect_arredondado(cx - 9.0, cy - 9.0, 18.0, 18.0, 9.0, palette.accents[1], 1.0);
            frame.texto("ligado", &f.negrito, 17.0, x + largura / 2.0, y + 72.0, palette.accents[1], Alinhamento::Centro);
            let nome = encurtar(&p.nome, &f.negrito, 13.0, largura - 16.0);
            frame.texto(&nome, &f.negrito, 13.0, x + largura / 2.0, y + 91.0, palette.text, Alinhamento::Centro);
            let detalhe = encurtar(&p.detalhe, &f.medio, 10.0, largura - 16.0);
            frame.texto(&detalhe, &f.medio, 10.0, x + largura / 2.0, y + 105.0, palette.text_dim, Alinhamento::Centro);
            continue;
        };
        let cor = if percentual <= 15 {
            VERMELHO
        } else if percentual <= 30 {
            AMBAR
        } else {
            VERDE
        };

        // Bateria: corpo com contorno, polo à direita e preenchimento pelo nível.
        let (bw, bh) = (58.0, 28.0);
        let (bx, by) = (x + (largura - bw - 5.0) / 2.0, y + 16.0);
        frame.rect_arredondado_contorno(bx, by, bw, bh, 7.0, 2.2, palette.text_dim, 1.0);
        frame.rect_arredondado(bx + bw + 1.5, by + bh / 2.0 - 5.5, 4.0, 11.0, 2.0, palette.text_dim, 1.0);
        let interno = bw - 8.0;
        let nivel = interno * (percentual.min(100) as f32 / 100.0);
        if nivel > 0.5 {
            frame.rect_arredondado(bx + 4.0, by + 4.0, nivel.max(4.0), bh - 8.0, 3.5, cor, 1.0);
        }
        if p.carregando {
            let (cx, cy, k) = (bx + bw / 2.0, by + bh / 2.0, 0.85);
            let raio: Vec<(f32, f32)> = [(1.5, -11.0), (-6.0, 1.5), (-0.5, 1.5), (-1.5, 11.0), (6.0, -1.5), (0.5, -1.5)]
                .iter()
                .map(|(px, py)| (cx + px * k, cy + py * k))
                .collect();
            frame.poligono(&raio, Rgb(255, 255, 255), 1.0);
        }

        let pct = format!("{percentual}%");
        frame.texto(&pct, &f.negrito, 20.0, x + largura / 2.0, y + 72.0, cor, Alinhamento::Centro);
        let nome = encurtar(&p.nome, &f.negrito, 13.0, largura - 16.0);
        frame.texto(&nome, &f.negrito, 13.0, x + largura / 2.0, y + 91.0, palette.text, Alinhamento::Centro);
        let detalhe = encurtar(&p.detalhe, &f.medio, 10.0, largura - 16.0);
        frame.texto(&detalhe, &f.medio, 10.0, x + largura / 2.0, y + 105.0, palette.text_dim, Alinhamento::Centro);
    }
    frame.rodape_omitidos(lista.len().saturating_sub(cabem), palette);
    frame
}

/// Corta o texto com "…" até caber em `largura_max`.
fn encurtar(texto: &str, fonte: &Font, px: f32, largura_max: f32) -> String {
    if largura_texto(texto, fonte, px) <= largura_max {
        return texto.to_string();
    }
    let mut chars: Vec<char> = texto.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidato = format!("{}…", chars.iter().collect::<String>().trim_end());
        if largura_texto(&candidato, fonte, px) <= largura_max {
            return candidato;
        }
    }
    "…".to_string()
}

/// Noto Sans (SIL OFL 1.1), embutida para o display ficar igual em qualquer sistema.
struct Fontes {
    negrito: Font,
    medio: Font,
}

fn fontes() -> &'static Fontes {
    static FONTES: OnceLock<Fontes> = OnceLock::new();
    FONTES.get_or_init(|| {
        let carregar = |bytes: &'static [u8]| Font::from_bytes(bytes, FontSettings::default()).expect("fonte embutida válida");
        Fontes {
            negrito: carregar(include_bytes!("../fonts/noto-sans-bold.ttf")),
            medio: carregar(include_bytes!("../fonts/noto-sans-medium.ttf")),
        }
    })
}

fn largura_texto(texto: &str, fonte: &Font, px: f32) -> f32 {
    texto.chars().map(|c| fonte.metrics(c, px).advance_width).sum()
}

/// Maior tamanho até `px` em que o texto cabe em `largura_max`.
fn caber(texto: &str, fonte: &Font, px: f32, largura_max: f32) -> f32 {
    let largura = largura_texto(texto, fonte, px);
    if largura <= largura_max || largura <= 0.0 {
        px
    } else {
        (px * largura_max / largura).floor().max(8.0)
    }
}

#[derive(Clone, Copy)]
enum Alinhamento {
    Esquerda,
    Centro,
    Direita,
}

/// Framebuffer RGBA8 (alfa sempre 255).
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct RingSpec {
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
}

struct BarSpec {
    x0: f32,
    x1: f32,
    y: f32,
    radius: f32,
}

struct GraphSpec {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Layout {
    rings: [RingSpec; 3],
    bars: [BarSpec; 2],
    graph: GraphSpec,
    /// Rodapé em faixa própria (paisagem): FPS grande à esquerda, gráfico com legenda.
    faixa: bool,
    /// Tamanho do valor no anel grande e nos pequenos.
    valor_grande: f32,
    valor_pequeno: f32,
}

impl Layout {
    fn portrait() -> Self {
        Self {
            rings: [
                RingSpec { cx: 160.0, cy: 122.0, radius: 94.0, thickness: 16.0 },
                RingSpec { cx: 88.0, cy: 288.0, radius: 56.0, thickness: 11.0 },
                RingSpec { cx: 232.0, cy: 288.0, radius: 56.0, thickness: 11.0 },
            ],
            bars: [
                BarSpec { x0: 30.0, x1: 290.0, y: 384.0, radius: 5.0 },
                BarSpec { x0: 30.0, x1: 290.0, y: 420.0, radius: 5.0 },
            ],
            graph: GraphSpec { x: 30.0, y: 436.0, w: 260.0, h: 30.0 },
            faixa: false,
            valor_grande: 40.0,
            valor_pequeno: 22.0,
        }
    }

    fn landscape() -> Self {
        Self {
            // CPU grande à esquerda; GPU e RAM à direita com disco e rede embaixo;
            // faixa inteira no rodapé para FPS e frame time.
            rings: [
                RingSpec { cx: 120.0, cy: 118.0, radius: 100.0, thickness: 17.0 },
                RingSpec { cx: 304.0, cy: 70.0, radius: 52.0, thickness: 10.0 },
                RingSpec { cx: 414.0, cy: 70.0, radius: 52.0, thickness: 10.0 },
            ],
            bars: [
                BarSpec { x0: 254.0, x1: 464.0, y: 166.0, radius: 5.0 },
                BarSpec { x0: 254.0, x1: 464.0, y: 208.0, radius: 5.0 },
            ],
            graph: GraphSpec { x: 156.0, y: 246.0, w: 308.0, h: 38.0 },
            faixa: true,
            valor_grande: 44.0,
            valor_pequeno: 20.0,
        }
    }
}

/// Compõe um quadro completo do display.
pub fn render(readings: &Readings, palette: &Palette, landscape: bool) -> Frame {
    let (w, h) = if landscape { (HEIGHT, WIDTH) } else { (WIDTH, HEIGHT) };
    let layout = if landscape { Layout::landscape() } else { Layout::portrait() };
    let mut frame = Frame::new(w, h);
    frame.vertical_gradient(palette.bg_top, palette.bg_bottom);

    let f = fontes();
    let t = &readings.textos;
    let ring_values = [readings.cpu, readings.gpu, readings.ram];
    let ou = |texto: &str, padrao: &'static str| if texto.is_empty() { padrao.to_string() } else { texto.to_string() };
    let ring_textos = [
        (&t.cpu, ou(&t.rotulo_cpu, "CPU")),
        (&t.gpu, ou(&t.rotulo_gpu, "GPU")),
        (&t.ram, ou(&t.rotulo_ram, "RAM")),
    ];
    for (i, ring) in layout.rings.iter().enumerate() {
        frame.ring(ring.cx, ring.cy, ring.radius, ring.thickness, 1.0, palette.track);
        frame.ring(ring.cx, ring.cy, ring.radius, ring.thickness, ring_values[i], palette.accents[i]);

        let (valor, rotulo) = &ring_textos[i];
        let px = if i == 0 { layout.valor_grande } else { layout.valor_pequeno };
        // Encolhe valores longos ("15,4 GB") para não encostarem no traço do anel.
        let interior = (ring.radius - ring.thickness) * 2.0;
        let px = caber(valor, &f.negrito, px, interior * 0.82);
        let rotulo_px = caber(rotulo, &f.medio, (px * 0.42).max(11.0), interior * 0.78);
        let extra = match i {
            0 => t.cpu_extra.as_str(),
            1 => t.gpu_extra.as_str(),
            _ => "",
        };
        // Valor levemente acima do centro; rótulo logo abaixo. Nos anéis pequenos, a linha
        // extra (temperatura) empurra o bloco para cima para caber inteiro no anel.
        let mut base_valor = ring.cy + px * 0.30;
        if i > 0 && !extra.is_empty() {
            base_valor -= (rotulo_px + 6.0) / 2.0;
        }
        frame.texto(valor, &f.negrito, px, ring.cx, base_valor, palette.text, Alinhamento::Centro);
        frame.texto(rotulo, &f.medio, rotulo_px, ring.cx, base_valor + rotulo_px + 4.0, palette.text_dim, Alinhamento::Centro);
        if !extra.is_empty() {
            let y = base_valor + 2.0 * rotulo_px + if i == 0 { 10.0 } else { 7.0 };
            frame.texto(extra, &f.medio, rotulo_px, ring.cx, y, palette.accents[i], Alinhamento::Centro);
        }
    }

    let bar_values = [readings.disk, readings.net];
    let bar_textos = [(&t.disk, ou(&t.rotulo_disco, "Disco")), (&t.net, ou(&t.rotulo_rede, "Rede"))];
    for (i, bar) in layout.bars.iter().enumerate() {
        let cor = palette.accents[(i + 1) % 3];
        frame.capsule(bar.x0, bar.y, bar.x1, bar.y, bar.radius, palette.track, 1.0);
        let v = bar_values[i].clamp(0.0, 1.0);
        if v > 0.0 {
            let end = bar.x0 + (bar.x1 - bar.x0) * v;
            frame.capsule(bar.x0, bar.y, end, bar.y, bar.radius, cor, 1.0);
        }
        let (valor, rotulo) = &bar_textos[i];
        let base = bar.y - bar.radius - 7.0;
        let rotulo = encurtar(rotulo, &f.medio, 13.0, (bar.x1 - bar.x0) - largura_texto(valor, &f.negrito, 13.0) - 12.0);
        frame.texto(&rotulo, &f.medio, 13.0, bar.x0, base, palette.text_dim, Alinhamento::Esquerda);
        frame.texto(valor, &f.negrito, 13.0, bar.x1, base, palette.text, Alinhamento::Direita);
    }

    let aviso = readings.sem_fps.as_ref().filter(|_| readings.fps.is_none());
    if layout.faixa {
        match aviso {
            Some(a) => frame.faixa_aviso(a, palette, &layout.graph),
            None => frame.faixa_rodape(readings, palette, &layout.graph),
        }
    } else if let Some(a) = aviso {
        frame.aviso_retrato(a, palette, &layout.graph);
    } else {
        match readings.fps {
            Some(fps) => {
                // "144 FPS" à esquerda; o gráfico de frame time ocupa o resto.
                let g = &layout.graph;
                let px = 24.0;
                let valor = format!("{:.0}", fps);
                let base = g.y + g.h * 0.5 + px * 0.36;
                frame.texto(&valor, &f.negrito, px, g.x, base, palette.text, Alinhamento::Esquerda);
                let fim_valor = g.x + largura_texto(&valor, &f.negrito, px);
                frame.texto("FPS", &f.medio, 11.0, fim_valor + 4.0, base, palette.accents[2], Alinhamento::Esquerda);
                let x = fim_valor + 4.0 + largura_texto("FPS", &f.medio, 11.0) + 10.0;
                let grafico = GraphSpec { x, y: g.y, w: (g.x + g.w - x).max(10.0), h: g.h };
                frame.sparkline(&readings.frametimes, &grafico, palette.accents[2]);
            }
            None => frame.sparkline(&readings.history, &layout.graph, palette.accents[0]),
        }
    }
    frame
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Self { width, height, rgba }
    }

    /// Converte para RGB565 little-endian, o formato de pixel do protocolo "rev A".
    pub fn to_rgb565_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity((self.width * self.height * 2) as usize);
        for px in self.rgba.chunks_exact(4) {
            let r = (px[0] as u16) >> 3;
            let g = (px[1] as u16) >> 2;
            let b = (px[2] as u16) >> 3;
            out.extend_from_slice(&((r << 11) | (g << 5) | b).to_le_bytes());
        }
        out
    }

    /// Retângulo de cantos arredondados, com antisserrilhado.
    #[allow(clippy::too_many_arguments)]
    fn rect_arredondado(&mut self, x: f32, y: f32, w: f32, h: f32, raio: f32, cor: Rgb, alfa: f32) {
        self.rect_sdf(x, y, w, h, raio, None, cor, alfa);
    }

    /// Só o contorno, com `espessura` para dentro.
    #[allow(clippy::too_many_arguments)]
    fn rect_arredondado_contorno(&mut self, x: f32, y: f32, w: f32, h: f32, raio: f32, espessura: f32, cor: Rgb, alfa: f32) {
        self.rect_sdf(x, y, w, h, raio, Some(espessura), cor, alfa);
    }

    #[allow(clippy::too_many_arguments)]
    fn rect_sdf(&mut self, x: f32, y: f32, w: f32, h: f32, raio: f32, contorno: Option<f32>, cor: Rgb, alfa: f32) {
        let raio = raio.min(w / 2.0).min(h / 2.0);
        let (cx, cy, mx, my) = (x + w / 2.0, y + h / 2.0, w / 2.0 - raio, h / 2.0 - raio);
        let (x0, y0, x1, y1) = self.bounds(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0);
        for py in y0..y1 {
            for px in x0..x1 {
                // Distância com sinal até a borda (negativa dentro).
                let qx = (px as f32 + 0.5 - cx).abs() - mx;
                let qy = (py as f32 + 0.5 - cy).abs() - my;
                let fora = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let d = fora + qx.max(qy).min(0.0) - raio;
                let mut cobertura = (0.5 - d).clamp(0.0, 1.0);
                if let Some(e) = contorno {
                    cobertura *= (d + e + 0.5).clamp(0.0, 1.0);
                }
                if cobertura > 0.0 {
                    self.blend(px, py, cor, cobertura * alfa);
                }
            }
        }
    }

    /// Polígono preenchido (par-ímpar), com 4 amostras por pixel.
    fn poligono(&mut self, pontos: &[(f32, f32)], cor: Rgb, alfa: f32) {
        if pontos.len() < 3 {
            return;
        }
        let dentro = |x: f32, y: f32| {
            let mut sim = false;
            let mut j = pontos.len() - 1;
            for i in 0..pontos.len() {
                let ((xi, yi), (xj, yj)) = (pontos[i], pontos[j]);
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                    sim = !sim;
                }
                j = i;
            }
            sim
        };
        let min_x = pontos.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let max_x = pontos.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let min_y = pontos.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let max_y = pontos.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let (x0, y0, x1, y1) = self.bounds(min_x, min_y, max_x + 1.0, max_y + 1.0);
        for py in y0..y1 {
            for px in x0..x1 {
                let amostras = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
                    .iter()
                    .filter(|(dx, dy)| dentro(px as f32 + dx, py as f32 + dy))
                    .count();
                if amostras > 0 {
                    self.blend(px, py, cor, alfa * amostras as f32 / 4.0);
                }
            }
        }
    }

    fn indicador(&mut self, ind: Indicador, palette: &Palette) {
        if ind.total < 2 {
            return;
        }
        let passo = 12.0;
        let y = self.height as f32 - 7.0;
        let x0 = self.width as f32 / 2.0 - passo * (ind.total as f32 - 1.0) / 2.0;
        for i in 0..ind.total {
            let x = x0 + i as f32 * passo;
            let (cor, r) = if i == ind.atual { (palette.accents[0], 3.2) } else { (palette.text_dim, 2.4) };
            self.capsule(x, y, x, y, r, cor, if i == ind.atual { 1.0 } else { 0.5 });
        }
        if ind.travado {
            // Cadeado logo à direita das bolinhas: alça (contorno) e corpo.
            let cx = x0 + passo * (ind.total as f32 - 1.0) + 14.0;
            self.rect_arredondado_contorno(cx - 3.0, y - 7.5, 6.0, 7.0, 3.0, 1.4, palette.text_dim, 1.0);
            self.rect_arredondado(cx - 4.5, y - 3.0, 9.0, 7.0, 1.6, palette.text_dim, 1.0);
        }
    }

    /// Rodapé em faixa (paisagem): FPS grande à esquerda e gráfico com legenda.
    /// Sem jogo aberto mostra "—" e o histórico da CPU, para a faixa não ficar vazia.
    fn faixa_rodape(&mut self, r: &Readings, palette: &Palette, g: &GraphSpec) {
        let f = fontes();
        let topo = g.y - 12.0;
        // Divisória discreta entre os medidores e a faixa.
        self.capsule(20.0, topo, self.width as f32 - 20.0, topo, 0.6, palette.track, 1.0);
        let centro_x = 20.0 + (g.x - 20.0 - 14.0) / 2.0;
        let (valor, cor_valor, grafico, cor_grafico, legenda) = match r.fps {
            Some(fps) => (format!("{fps:.0}"), palette.text, &r.frametimes, palette.accents[2], "FRAME TIME"),
            None => ("—".to_string(), palette.text_dim, &r.history, palette.accents[0], "CPU · ÚLTIMO MINUTO"),
        };
        let px = caber(&valor, &f.negrito, 40.0, g.x - 20.0 - 14.0);
        self.texto(&valor, &f.negrito, px, centro_x, g.y + 26.0, cor_valor, Alinhamento::Centro);
        self.texto("FPS", &f.medio, 12.0, centro_x, g.y + 44.0, palette.accents[2], Alinhamento::Centro);
        self.sparkline(grafico, g, cor_grafico);
        self.texto(legenda, &f.medio, 9.5, g.x + g.w / 2.0, g.y + g.h + 13.0, palette.text_dim, Alinhamento::Centro);
    }

    /// Faixa do rodapé (paisagem) quando o jogo aberto não informa o FPS.
    fn faixa_aviso(&mut self, a: &SemFps, palette: &Palette, g: &GraphSpec) {
        let f = fontes();
        let topo = g.y - 12.0;
        self.capsule(20.0, topo, self.width as f32 - 20.0, topo, 0.6, palette.track, 1.0);
        let (cx, largura) = (self.width as f32 / 2.0, self.width as f32 - 40.0);
        let titulo = encurtar(&a.titulo, &f.negrito, 15.0, largura);
        self.texto(&titulo, &f.negrito, 15.0, cx, g.y + 8.0, palette.text, Alinhamento::Centro);
        let px = caber(&a.instrucao, &f.medio, 12.0, largura);
        self.texto(&a.instrucao, &f.medio, px, cx, g.y + 25.0, palette.text_dim, Alinhamento::Centro);
        if !a.comando.is_empty() {
            let w = largura_texto(&a.comando, &f.negrito, 17.0) + 28.0;
            self.rect_arredondado(cx - w / 2.0, g.y + 32.0, w, 25.0, 8.0, palette.track, 1.0);
            self.texto(&a.comando, &f.negrito, 17.0, cx, g.y + 50.0, palette.text, Alinhamento::Centro);
        }
    }

    /// O mesmo aviso no espaço do gráfico em retrato: título e comando (ou instrução).
    fn aviso_retrato(&mut self, a: &SemFps, palette: &Palette, g: &GraphSpec) {
        let f = fontes();
        let (cx, largura) = (g.x + g.w / 2.0, g.w);
        let titulo = encurtar(&a.titulo, &f.medio, 12.0, largura);
        self.texto(&titulo, &f.medio, 12.0, cx, g.y + 11.0, palette.text_dim, Alinhamento::Centro);
        let destaque = if a.comando.is_empty() { &a.instrucao } else { &a.comando };
        let px = caber(destaque, &f.negrito, 15.0, largura);
        self.texto(destaque, &f.negrito, px, cx, g.y + 28.0, palette.text, Alinhamento::Centro);
    }

    fn rodape_omitidos(&mut self, omitidos: usize, palette: &Palette) {
        if omitidos > 0 {
            let texto = format!("+{omitidos} não couberam");
            let x = self.width as f32 - 20.0;
            self.texto(&texto, &fontes().medio, 11.0, x, 36.0, palette.text_dim, Alinhamento::Direita);
        }
    }

    /// Escreve `texto` com a linha de base em `base`; `x` é a âncora conforme o alinhamento.
    #[allow(clippy::too_many_arguments)]
    fn texto(&mut self, texto: &str, fonte: &Font, px: f32, x: f32, base: f32, cor: Rgb, alinhamento: Alinhamento) {
        if texto.is_empty() {
            return;
        }
        let largura = largura_texto(texto, fonte, px);
        let mut cursor = match alinhamento {
            Alinhamento::Esquerda => x,
            Alinhamento::Centro => x - largura / 2.0,
            Alinhamento::Direita => x - largura,
        };
        for c in texto.chars() {
            let (m, cobertura) = fonte.rasterize(c, px);
            // `ymin` é a distância (para cima) da base até o fundo do glifo.
            let gx = (cursor + m.xmin as f32).round() as i32;
            let gy = (base - m.ymin as f32 - m.height as f32).round() as i32;
            for linha in 0..m.height {
                for coluna in 0..m.width {
                    let a = cobertura[linha * m.width + coluna];
                    if a > 0 {
                        self.blend(gx + coluna as i32, gy + linha as i32, cor, a as f32 / 255.0);
                    }
                }
            }
            cursor += m.advance_width;
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: Rgb, alpha: f32) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let i = ((y as u32 * self.width + x as u32) * 4) as usize;
        for (k, ch) in [c.0, c.1, c.2].into_iter().enumerate() {
            let old = self.rgba[i + k] as f32;
            self.rgba[i + k] = (old + (ch as f32 - old) * a).round() as u8;
        }
    }

    fn bounds(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> (i32, i32, i32, i32) {
        (
            (x0.floor() as i32).max(0),
            (y0.floor() as i32).max(0),
            (x1.ceil() as i32).min(self.width as i32),
            (y1.ceil() as i32).min(self.height as i32),
        )
    }

    fn vertical_gradient(&mut self, top: Rgb, bottom: Rgb) {
        let h = self.height.max(2) - 1;
        for y in 0..self.height {
            let t = y as f32 / h as f32;
            let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            let c = [lerp(top.0, bottom.0), lerp(top.1, bottom.1), lerp(top.2, bottom.2)];
            let row = (y * self.width * 4) as usize;
            for px in self.rgba[row..row + (self.width * 4) as usize].chunks_exact_mut(4) {
                px[..3].copy_from_slice(&c);
            }
        }
    }

    /// Anel com antisserrilhado; `value` é a fração preenchida a partir do topo, no sentido horário.
    fn ring(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, value: f32, c: Rgb) {
        let value = value.clamp(0.0, 1.0);
        if value <= 0.0 {
            return;
        }
        let inner = radius - thickness;
        let (x0, y0, x1, y1) = self.bounds(cx - radius - 1.0, cy - radius - 1.0, cx + radius + 1.0, cy + radius + 1.0);
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = (radius - d + 0.5).clamp(0.0, 1.0) * (d - inner + 0.5).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                if value < 1.0 && dx.atan2(-dy).rem_euclid(TAU) / TAU > value {
                    continue;
                }
                self.blend(x, y, c, cov);
            }
        }
        if value < 1.0 {
            // Pontas arredondadas.
            let mid = radius - thickness / 2.0;
            let r = thickness / 2.0;
            self.capsule(cx, cy - mid, cx, cy - mid, r, c, 1.0);
            let a = value * TAU;
            let (ex, ey) = (cx + mid * a.sin(), cy - mid * a.cos());
            self.capsule(ex, ey, ex, ey, r, c, 1.0);
        }
    }

    /// Segmento com pontas redondas (um disco quando a == b).
    #[allow(clippy::too_many_arguments)]
    fn capsule(&mut self, ax: f32, ay: f32, bx: f32, by: f32, radius: f32, c: Rgb, alpha: f32) {
        let (x0, y0, x1, y1) = self.bounds(
            ax.min(bx) - radius - 1.0,
            ay.min(by) - radius - 1.0,
            ax.max(bx) + radius + 1.0,
            ay.max(by) + radius + 1.0,
        );
        let (vx, vy) = (bx - ax, by - ay);
        let len2 = vx * vx + vy * vy;
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = if len2 > 0.0 { (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let (qx, qy) = (ax + vx * t - px, ay + vy * t - py);
                let cov = (radius - (qx * qx + qy * qy).sqrt() + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, cov * alpha);
                }
            }
        }
    }

    fn sparkline(&mut self, series: &[f32], g: &GraphSpec, c: Rgb) {
        if series.len() < 2 {
            return;
        }
        let n = (series.len() - 1) as f32;
        let point = |i: usize| (g.x + g.w * i as f32 / n, g.y + g.h * (1.0 - series[i].clamp(0.0, 1.0)));

        // Área sob a curva, esmaecendo para baixo.
        let bottom = g.y + g.h;
        for x in (g.x as i32)..((g.x + g.w) as i32) {
            let f = ((x as f32 + 0.5 - g.x) / g.w * n).clamp(0.0, n);
            let i = (f.floor() as usize).min(series.len() - 2);
            let v = series[i] + (series[i + 1] - series[i]) * (f - i as f32);
            let top = g.y + g.h * (1.0 - v.clamp(0.0, 1.0));
            for y in (top as i32)..(bottom as i32) {
                let fade = 1.0 - (y as f32 - top) / (bottom - top).max(1.0);
                self.blend(x, y, c, 0.28 * fade);
            }
        }

        for i in 0..series.len() - 1 {
            let (ax, ay) = point(i);
            let (bx, by) = point(i + 1);
            self.capsule(ax, ay, bx, by, 1.3, c, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        Palette {
            bg_top: Rgb(10, 10, 20),
            bg_bottom: Rgb(0, 0, 0),
            track: Rgb(40, 40, 50),
            accents: [Rgb(255, 0, 0), Rgb(0, 255, 0), Rgb(0, 0, 255)],
            text: Rgb(255, 255, 255),
            text_dim: Rgb(128, 128, 128),
        }
    }

    #[test]
    fn paginas_cabem_e_contam_o_que_sobrou() {
        let janela = |u| JanelaIa { rotulo: "Janela de 5 horas".into(), fracao: Some(u), reseta: "reseta em 1h".into() };
        let conta = ContaIa { nome: "Pessoal".into(), provedor: "Claude Code".into(), janelas: vec![janela(0.5), janela(0.95)], ..Default::default() };
        let contas = vec![conta; 6];
        // Retrato: 3 contas de 2 janelas cabem (130 px cada em 404 px úteis); paisagem: 2 colunas de 1.
        let conta_px = 26.0 + 2.0 * 46.0 + 12.0;
        let mut fluxo = Fluxo::novo(WIDTH, HEIGHT, false);
        assert_eq!((0..6).filter(|_| fluxo.reservar(conta_px).is_some()).count(), 3);
        let mut fluxo = Fluxo::novo(HEIGHT, WIDTH, true);
        let posicoes: Vec<_> = (0..6).filter_map(|_| fluxo.reservar(conta_px)).collect();
        assert_eq!(posicoes.len(), 2);
        assert!(posicoes[0].0 < posicoes[1].0, "uma conta em cada coluna");
        for landscape in [false, true] {
            let q = render_pagina(&Pagina::Ias(&contas), &palette(), landscape, Indicador { atual: 1, total: 3, travado: false });
            assert_eq!(q.rgba.len(), (WIDTH * HEIGHT * 4) as usize);
        }
        let p = Periferico { nome: "Um nome de periférico muito comprido demais".into(), detalhe: "Mouse".into(), percentual: Some(12), carregando: true };
        render_pagina(&Pagina::Perifericos(&[p]), &palette(), false, Indicador::default());
    }

    #[test]
    fn contas_de_ia_se_adaptam_para_caber() {
        let janela = JanelaIa { rotulo: "Janela de 7 dias".into(), fracao: Some(0.4), reseta: "reseta em 4d 15h · 04/12 08:00".into() };
        let conta = |janelas: usize| ContaIa { nome: "Pessoal".into(), janelas: vec![janela.clone(); janelas], ..Default::default() };
        // O caso comum: duas contas com duas janelas e uma com uma só.
        let tres = [conta(2), conta(2), conta(1)];
        for (landscape, esperado) in [(true, EstiloIa::Colunas), (false, EstiloIa::Barras)] {
            let (w, h) = if landscape { (HEIGHT, WIDTH) } else { (WIDTH, HEIGHT) };
            assert_eq!(distribuir_ias(&tres[..1], w, h, landscape).0, EstiloIa::Aneis, "uma conta usa os medidores grandes");
            assert_eq!(distribuir_ias(&tres, w, h, landscape).0, esperado);
            // Até seis contas de duas janelas, todas aparecem sem sair da tela nem se sobrepor.
            for n in 1..=6 {
                let contas = vec![conta(2); n];
                let (_, areas) = distribuir_ias(&contas, w, h, landscape);
                assert_eq!(areas.len(), n, "{n} contas, paisagem={landscape}");
                for (i, a) in areas.iter().enumerate() {
                    assert!(a.x >= 0.0 && a.x + a.w <= w as f32 && a.y + a.h <= h as f32 - 18.0, "{a:?}");
                    for b in &areas[i + 1..] {
                        assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y, "{a:?} {b:?}");
                    }
                }
                render_ias(&contas, &palette(), landscape);
            }
            let demais = vec![conta(2); 9];
            assert!(distribuir_ias(&demais, w, h, landscape).1.len() < 9);
            render_ias(&demais, &palette(), landscape);
        }
    }

    #[test]
    fn retangulo_arredondado_e_contorno() {
        let mut q = Frame::new(40, 40);
        q.rect_arredondado(5.0, 5.0, 30.0, 30.0, 8.0, Rgb(255, 255, 255), 1.0);
        let px = |q: &Frame, x: u32, y: u32| q.rgba[((y * 40 + x) * 4) as usize];
        assert_eq!(px(&q, 20, 20), 255, "centro preenchido");
        assert_eq!(px(&q, 5, 5), 0, "canto arredondado fica vazio");
        let mut c = Frame::new(40, 40);
        c.rect_arredondado_contorno(5.0, 5.0, 30.0, 30.0, 8.0, 2.0, Rgb(255, 255, 255), 1.0);
        assert_eq!(px(&c, 20, 20), 0, "contorno não preenche o meio");
        assert_eq!(px(&c, 20, 5), 255, "borda de cima pintada");
    }

    #[test]
    fn encurta_com_reticencias() {
        let f = fontes();
        assert_eq!(encurtar("MX", &f.negrito, 15.0, 200.0), "MX");
        let curto = encurtar("Logitech MX Master 3S for Mac", &f.negrito, 15.0, 80.0);
        assert!(curto.ends_with('…') && largura_texto(&curto, &f.negrito, 15.0) <= 80.0, "{curto}");
    }

    #[test]
    fn texto_pinta_pixels_e_respeita_alinhamento() {
        let f = fontes();
        let pintados = |al: Alinhamento| {
            let mut q = Frame::new(200, 60);
            q.texto("62%", &f.negrito, 30.0, 100.0, 40.0, Rgb(255, 255, 255), al);
            let xs: Vec<u32> = (0..60u32)
                .flat_map(|y| (0..200u32).map(move |x| (x, y)))
                .filter(|&(x, y)| q.rgba[((y * 200 + x) * 4) as usize] > 128)
                .map(|(x, _)| x)
                .collect();
            (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
        };
        let (e0, _) = pintados(Alinhamento::Esquerda);
        let (c0, c1) = pintados(Alinhamento::Centro);
        let (_, d1) = pintados(Alinhamento::Direita);
        assert!(e0 >= 100, "à esquerda começa na âncora");
        assert!(d1 <= 100, "à direita termina na âncora");
        assert!(c0 < 100 && c1 > 100, "centralizado cruza a âncora");
    }

    #[test]
    fn render_respeita_a_orientacao() {
        let r = Readings { cpu: 0.5, history: vec![0.1, 0.9, 0.4], ..Default::default() };
        let p = render(&r, &palette(), false);
        assert_eq!((p.width, p.height), (WIDTH, HEIGHT));
        assert_eq!(p.rgba.len(), (WIDTH * HEIGHT * 4) as usize);
        let l = render(&r, &palette(), true);
        assert_eq!((l.width, l.height), (HEIGHT, WIDTH));
    }

    #[test]
    fn rgb565_little_endian() {
        let mut f = Frame::new(2, 1);
        f.rgba[..3].copy_from_slice(&[255, 255, 255]);
        f.rgba[4..7].copy_from_slice(&[255, 0, 0]);
        assert_eq!(f.to_rgb565_le(), vec![0xFF, 0xFF, 0x00, 0xF8]);
    }

    #[test]
    fn anel_preenche_so_a_fracao_pedida() {
        let mut f = Frame::new(100, 100);
        f.ring(50.0, 50.0, 40.0, 10.0, 0.25, Rgb(255, 255, 255));
        let px = |x: u32, y: u32| f.rgba[((y * 100 + x) * 4) as usize];
        assert_eq!(px(75, 25), 255, "nordeste (~13%) deve estar pintado");
        assert_eq!(px(14, 50), 0, "esquerda (75%) deve estar vazia");
    }
}
