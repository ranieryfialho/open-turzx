//! Salva um quadro de exemplo como PNG, em tamanho real (para revisar o layout).
//! `cargo run -p open-turzx-core --example quadro_png -- saida.png [--paisagem] [--ias [--contas=N] | --perifericos | --sem-fps]`

use open_turzx_core::{render_pagina, ContaIa, Indicador, JanelaIa, Pagina, Palette, Periferico, Readings, Rgb, SemFps, Textos};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let saida = args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "quadro.png".into());
    let paisagem = args.iter().any(|a| a == "--paisagem");
    let paleta = Palette {
        bg_top: Rgb(0x1a, 0x10, 0x33),
        bg_bottom: Rgb(0x07, 0x07, 0x12),
        track: Rgb(0x2a, 0x25, 0x40),
        accents: [Rgb(0x8b, 0x5c, 0xf6), Rgb(0x22, 0xd3, 0xee), Rgb(0xf4, 0x72, 0xb6)],
        text: Rgb(0xee, 0xf0, 0xf6),
        text_dim: Rgb(0x9c, 0xa3, 0xb4),
    };
    let textos = Textos {
        cpu: "62%".into(),
        cpu_extra: "71 °C".into(),
        gpu_extra: "48 °C".into(),
        gpu: "35%".into(),
        ram: "15,4 GB".into(),
        disk: "110 MB/s".into(),
        net: "35,0 MB/s".into(),
        rotulo_cpu: "Ryzen 7 3700X".into(),
        rotulo_gpu: "RTX 5060 Ti".into(),
        rotulo_ram: "RAM · 32 GB".into(),
        rotulo_disco: "Disco · ADATA SX6000PNP".into(),
        rotulo_rede: "Rede · enp34s0".into(),
    };
    let history = (0..40).map(|i| 0.45 + 0.35 * (i as f32 * 0.35).sin()).collect();
    // --fps: simula um jogo aberto (o gráfico do rodapé vira FPS).
    let com_fps = args.iter().any(|a| a == "--fps");
    // Frame time estável com dois engasgos.
    let frametimes: Vec<f32> = (0..90).map(|i| if i == 30 || i == 71 { 0.85 } else { 0.42 + 0.04 * ((i as f32) * 0.7).sin() }).collect();
    let leituras = Readings {
        cpu: 0.62,
        gpu: 0.35,
        ram: 0.48,
        disk: 0.2,
        net: 0.7,
        history,
        textos,
        fps: com_fps.then_some(144.0),
        frametimes: if com_fps { frametimes } else { Vec::new() },
        // --sem-fps: jogo aberto sem o MangoHud.
        sem_fps: args.iter().any(|a| a == "--sem-fps").then(|| SemFps {
            titulo: "Sem FPS: Magic: The Gathering Arena".into(),
            instrucao: "No Steam, nas opções de inicialização do jogo:".into(),
            comando: "mangohud %command%".into(),
        }),
    };
    let janela = |rotulo: &str, u: f32, reseta: &str| JanelaIa { rotulo: rotulo.into(), fracao: Some(u), reseta: reseta.into() };
    let contas = [
        ContaIa {
            nome: "Pessoal".into(),
            provedor: "Claude Code".into(),
            marca: Rgb(0xd9, 0x77, 0x57),
            sigla: "C".into(),
            janelas: vec![
                janela("Janela de 5 horas", 0.62, "reseta em 2h12 · 13:00"),
                janela("Janela de 7 dias", 0.81, "reseta em 4d 4h · 02/12 15:47"),
            ],
        },
        ContaIa {
            nome: "Trabalho".into(),
            provedor: "Google Antigravity".into(),
            marca: Rgb(0x4f, 0x8d, 0xf7),
            sigla: "A".into(),
            janelas: vec![janela("Janela de 5 horas", 0.93, "reseta em 46 min · 11:34")],
        },
    ];
    // --contas=N: repete as contas de exemplo, para revisar como o layout se adapta.
    let quantas = args.iter().find_map(|a| a.strip_prefix("--contas=")).and_then(|n| n.parse().ok()).unwrap_or(contas.len());
    let contas: Vec<ContaIa> = contas.iter().cycle().take(quantas).cloned().collect();
    let p = |nome: &str, detalhe: &str, percentual| Periferico {
        nome: nome.into(),
        detalhe: detalhe.into(),
        percentual,
        carregando: detalhe.contains("carregando"),
    };
    let perifericos = vec![
        p("Arctis Nova 7", "Headset · Receptor USB", Some(64)),
        p("MX Master 3S", "Mouse · Receptor USB", Some(23)),
        p("MX Keys Mini", "Teclado · Bluetooth · carregando", Some(88)),
        p("DualSense", "Controle · Bluetooth", Some(12)),
        p("8BitDo Ultimate 2", "Controle · Receptor USB", None),
    ];
    let (pagina, atual) = if args.iter().any(|a| a == "--ias") {
        (Pagina::Ias(&contas), 1)
    } else if args.iter().any(|a| a == "--perifericos") {
        (Pagina::Perifericos(&perifericos), 2)
    } else {
        (Pagina::Sistema(&leituras), 0)
    };
    let q = render_pagina(&pagina, &paleta, paisagem, Indicador { atual, total: 3, travado: args.iter().any(|a| a == "--travado") });
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(&saida)?), q.width, q.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&q.rgba)?;
    println!("{saida}");
    Ok(())
}
