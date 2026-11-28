//! Temas do display: os incluídos no app e os criados no Editor.
//!
//! Cada tema personalizado é um arquivo `.tema` (uma `chave=#rrggbb` por linha)
//! em `temas/`, dentro da pasta de configuração do usuário.

use std::path::{Path, PathBuf};

use open_turzx_core::{Palette, Rgb};

#[derive(Clone, Debug, PartialEq)]
pub struct ThemeDef {
    pub name: String,
    pub palette: Palette,
    /// Criado pelo usuário (pode ser regravado e excluído).
    pub personalizado: bool,
}

/// Cores editáveis, na ordem mostrada no Editor: (chave no arquivo, rótulo).
pub const CORES: [(&str, &str); 8] = [
    ("fundo_topo", "Fundo · topo"),
    ("fundo_base", "Fundo · base"),
    ("trilho", "Trilho dos medidores"),
    ("destaque_1", "Destaque 1 · CPU"),
    ("destaque_2", "Destaque 2 · GPU"),
    ("destaque_3", "Destaque 3 · RAM"),
    ("texto", "Texto"),
    ("texto_secundario", "Texto secundário"),
];

pub fn cor(p: &Palette, i: usize) -> Rgb {
    match i {
        0 => p.bg_top,
        1 => p.bg_bottom,
        2 => p.track,
        3..=5 => p.accents[i - 3],
        6 => p.text,
        _ => p.text_dim,
    }
}

pub fn definir_cor(p: &mut Palette, i: usize, c: Rgb) {
    match i {
        0 => p.bg_top = c,
        1 => p.bg_bottom = c,
        2 => p.track = c,
        3..=5 => p.accents[i - 3] = c,
        6 => p.text = c,
        _ => p.text_dim = c,
    }
}

fn rgb(hex: u32) -> Rgb {
    Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn incluido(name: &str, bg_top: u32, bg_bottom: u32, track: u32, accents: [u32; 3]) -> ThemeDef {
    ThemeDef {
        name: name.to_string(),
        palette: Palette {
            bg_top: rgb(bg_top),
            bg_bottom: rgb(bg_bottom),
            track: rgb(track),
            accents: accents.map(rgb),
            text: rgb(0xeef0f6),
            text_dim: rgb(0x9ca3b4),
        },
        personalizado: false,
    }
}

pub fn incluidos() -> Vec<ThemeDef> {
    vec![
        incluido("Aurora", 0x1a1033, 0x070712, 0x2a2540, [0x8b5cf6, 0x22d3ee, 0xf472b6]),
        incluido("Brasa", 0x2a0f08, 0x0c0504, 0x3a2420, [0xf97316, 0xef4444, 0xfacc15]),
        incluido("Oceano", 0x062033, 0x020a12, 0x1c3242, [0x38bdf8, 0x2dd4bf, 0x818cf8]),
        incluido("Neon", 0x1f0624, 0x07020a, 0x34203a, [0xff2bd6, 0x39ff88, 0x00e5ff]),
        incluido("Grafite", 0x1c1f24, 0x0a0b0d, 0x2e3238, [0xe5e7eb, 0x9ca3af, 0x60a5fa]),
        incluido("Floresta", 0x0b2014, 0x030a06, 0x1d3324, [0x4ade80, 0xa3e635, 0x2dd4bf]),
    ]
}

// ── Cores em texto e HSV ──

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Aceita "#rrggbb", "rrggbb" e "#rgb".
pub fn de_hex(texto: &str) -> Option<Rgb> {
    let s = texto.trim().trim_start_matches('#');
    let s = match s.len() {
        3 => s.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => s.to_string(),
        _ => return None,
    };
    let v = u32::from_str_radix(&s, 16).ok()?;
    Some(rgb(v))
}

/// (matiz 0–360, saturação 0–100, brilho 0–100).
pub fn para_hsv(c: Rgb) -> (f32, f32, f32) {
    let (r, g, b) = (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s * 100.0, max * 100.0)
}

pub fn de_hsv(h: f32, s: f32, v: f32) -> Rgb {
    let (h, s, v) = (h.rem_euclid(360.0), (s / 100.0).clamp(0.0, 1.0), (v / 100.0).clamp(0.0, 1.0));
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let canal = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb(canal(r), canal(g), canal(b))
}

// ── Arquivos ──

fn pasta() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "rafi", "open-turzx").map(|d| d.config_dir().join("temas"))
}

/// Nome de arquivo seguro: "Meu Tema!" → "meu-tema".
fn arquivo_de(nome: &str) -> String {
    let mut s: String = nome
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-');
    format!("{}.tema", if s.is_empty() { "tema" } else { s })
}

fn para_texto(t: &ThemeDef) -> String {
    let mut s = format!("# Tema do open-turzx\nnome={}\n", t.name);
    for (i, (chave, _)) in CORES.iter().enumerate() {
        s.push_str(&format!("{chave}={}\n", hex(cor(&t.palette, i))));
    }
    s
}

fn de_texto(texto: &str) -> Option<ThemeDef> {
    // Começa do primeiro tema incluído: cores ausentes ficam com um valor coerente.
    let mut t = incluidos().remove(0);
    t.personalizado = true;
    t.name.clear();
    for linha in texto.lines() {
        let Some((chave, valor)) = linha.split_once('=') else { continue };
        let (chave, valor) = (chave.trim(), valor.trim());
        if chave == "nome" {
            t.name = valor.to_string();
        } else if let (Some(i), Some(c)) = (CORES.iter().position(|(k, _)| *k == chave), de_hex(valor)) {
            definir_cor(&mut t.palette, i, c);
        }
    }
    (!t.name.is_empty()).then_some(t)
}

pub fn carregar_personalizados() -> Vec<ThemeDef> {
    pasta().map(|p| carregar_de(&p)).unwrap_or_default()
}

fn carregar_de(pasta: &Path) -> Vec<ThemeDef> {
    let Ok(entradas) = std::fs::read_dir(pasta) else { return Vec::new() };
    let mut temas: Vec<ThemeDef> = entradas
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "tema"))
        .filter_map(|e| de_texto(&std::fs::read_to_string(e.path()).ok()?))
        .collect();
    temas.sort_by_key(|t| t.name.to_lowercase());
    temas
}

pub fn salvar(t: &ThemeDef) -> std::io::Result<()> {
    let Some(p) = pasta() else { return Ok(()) };
    std::fs::create_dir_all(&p)?;
    std::fs::write(p.join(arquivo_de(&t.name)), para_texto(t))
}

pub fn excluir(nome: &str) -> std::io::Result<()> {
    let Some(p) = pasta() else { return Ok(()) };
    match std::fs::remove_file(p.join(arquivo_de(nome))) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// "Meu tema", "Meu tema 2"... sem repetir nome (nem arquivo) existente.
pub fn nome_livre(base: &str, temas: &[ThemeDef]) -> String {
    let base = if base.trim().is_empty() { "Meu tema" } else { base.trim() };
    let ocupado = |n: &str| temas.iter().any(|t| t.name.eq_ignore_ascii_case(n) || arquivo_de(&t.name) == arquivo_de(n));
    if !ocupado(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !ocupado(n)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_ida_e_volta() {
        assert_eq!(de_hex("#8b5cf6"), Some(Rgb(0x8b, 0x5c, 0xf6)));
        assert_eq!(de_hex("fff"), Some(Rgb(255, 255, 255)));
        assert_eq!(de_hex("#12345"), None);
        assert_eq!(de_hex("zzzzzz"), None);
        assert_eq!(hex(Rgb(1, 2, 255)), "#0102ff");
    }

    #[test]
    fn hsv_ida_e_volta() {
        for c in [Rgb(0x8b, 0x5c, 0xf6), Rgb(255, 0, 0), Rgb(0, 0, 0), Rgb(255, 255, 255), Rgb(0x2d, 0xd4, 0xbf)] {
            let (h, s, v) = para_hsv(c);
            let d = de_hsv(h, s, v);
            assert!((d.0 as i32 - c.0 as i32).abs() <= 1 && (d.1 as i32 - c.1 as i32).abs() <= 1 && (d.2 as i32 - c.2 as i32).abs() <= 1, "{c:?} → {d:?}");
        }
    }

    #[test]
    fn arquivo_ida_e_volta() {
        let mut t = incluidos().remove(2);
        t.name = "Pôr do sol".into();
        t.personalizado = true;
        assert_eq!(de_texto(&para_texto(&t)), Some(t));
        assert_eq!(arquivo_de("Meu Tema!"), "meu-tema.tema");
        assert_eq!(arquivo_de("???"), "tema.tema");
    }

    #[test]
    fn nomes_sem_repetir() {
        let mut temas = incluidos();
        assert_eq!(nome_livre("Lava", &temas), "Lava");
        assert_eq!(nome_livre("aurora", &temas), "aurora 2");
        temas.push(ThemeDef { name: "Meu tema".into(), ..temas[0].clone() });
        assert_eq!(nome_livre("  ", &temas), "Meu tema 2");
    }

    #[test]
    fn carrega_pasta() {
        let dir = std::env::temp_dir().join(format!("open-turzx-temas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.tema"), "nome=Zebra\ndestaque_1=#ff0000\n").unwrap();
        std::fs::write(dir.join("a.tema"), "nome=Abacate\n").unwrap();
        std::fs::write(dir.join("lixo.tema"), "sem nome\n").unwrap();
        std::fs::write(dir.join("outro.txt"), "nome=Ignorado\n").unwrap();
        let t = carregar_de(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Abacate", "Zebra"]);
        assert_eq!(t[1].palette.accents[0], Rgb(255, 0, 0));
    }
}
