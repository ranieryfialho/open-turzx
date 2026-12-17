//! Mostra a cota e o consumo do Antigravity deste computador.
//! `cargo run -p open-turzx-ai-usage --example antigravity_local`

fn main() {
    let Some(conta) = open_turzx_ai_usage::conta_local() else {
        return eprintln!("Antigravity não encontrado em ~/.gemini.");
    };
    match open_turzx_ai_usage::Armazem::padrao().and_then(|a| a.uso(&conta)) {
        Ok(janelas) => janelas.iter().for_each(|j| println!("{j:?}")),
        Err(e) => eprintln!("{e}"),
    }
}
