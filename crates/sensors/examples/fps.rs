//! Mostra o FPS e o frame time lidos do MangoHud por 10 s:
//! `cargo run -p open-turzx-sensors --example fps`.
use open_turzx_sensors::fps::{integracao, LeitorFps};

fn main() {
    let i = integracao();
    println!("integração ativa: {}, pasta: {}", i.ativa, i.pasta.display());
    let mut leitor = LeitorFps::new(i.pasta);
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        match leitor.ler() {
            Some(q) if !q.frametimes.is_empty() => {
                let soma: f32 = q.frametimes.iter().sum();
                let pior = q.frametimes.iter().copied().fold(0.0f32, f32::max);
                println!("{} · {} quadros · {:.0} FPS · pior quadro {:.1} ms", q.jogo, q.frametimes.len(), q.frametimes.len() as f32 * 1000.0 / soma, pior);
            }
            Some(q) => println!("{} · sem quadros novos", q.jogo),
            None => println!("sem jogo"),
        }
    }
}
