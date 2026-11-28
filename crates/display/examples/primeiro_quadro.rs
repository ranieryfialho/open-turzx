//! Mostra no display um quadro do compositor do open-turzx.
//! `cargo run -p open-turzx-display --example primeiro_quadro [--paisagem]`

use std::time::Instant;

use open_turzx_core::{render, Palette, Readings, Rgb, Textos};
use open_turzx_display::{localizar, Display, Orientacao};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paisagem = std::env::args().any(|a| a == "--paisagem");
    let caminho = localizar().ok_or("display não encontrado")?;
    println!("display em {caminho}");

    let mut display = Display::abrir_em(&caminho)?;
    display.ligar()?;
    display.brilho(80)?;
    // Na montagem padrão, a paisagem que fica em pé é a "invertida" do firmware.
    display.definir_orientacao(if paisagem { Orientacao::PaisagemInvertida } else { Orientacao::Retrato })?;

    let paleta = Palette {
        bg_top: Rgb(0x1a, 0x10, 0x33),
        bg_bottom: Rgb(0x07, 0x07, 0x12),
        track: Rgb(0x2a, 0x25, 0x40),
        accents: [Rgb(0x8b, 0x5c, 0xf6), Rgb(0x22, 0xd3, 0xee), Rgb(0xf4, 0x72, 0xb6)],
        text: Rgb(0xee, 0xf0, 0xf6),
        text_dim: Rgb(0x9c, 0xa3, 0xb4),
    };
    let historico: Vec<f32> = (0..40).map(|i| 0.45 + 0.35 * (i as f32 * 0.35).sin()).collect();
    let textos = Textos {
        cpu: "62%".into(),
        cpu_extra: "71 °C".into(),
        gpu: "35%".into(),
        ram: "15,4 GB".into(),
        disk: "110 MB/s".into(),
        net: "35,0 MB/s".into(),
        ..Default::default()
    };
    let leituras = Readings { cpu: 0.62, gpu: 0.35, ram: 0.48, disk: 0.2, net: 0.7, history: historico, textos, ..Default::default() };
    let quadro = render(&leituras, &paleta, paisagem);

    let inicio = Instant::now();
    display.desenhar_tela(&quadro.to_rgb565_le())?;
    println!("quadro {}×{} enviado em {:.0} ms", quadro.width, quadro.height, inicio.elapsed().as_secs_f64() * 1000.0);
    Ok(())
}
