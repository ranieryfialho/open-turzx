//! Lista os periféricos com bateria que o sistema enxerga agora.
//! `cargo run -p open-turzx-peripherals --example listar`

fn main() {
    match open_turzx_peripherals::ler_agora() {
        Ok(lista) if lista.is_empty() => println!("Nenhum periférico com bateria encontrado."),
        Ok(lista) => {
            for d in lista {
                println!("{:>4}  {:<10} {:<28} {:?} {}", d.percentual.map(|p| format!("{p}%")).unwrap_or_else(|| "--".into()), d.tipo.rotulo(), d.nome, d.estado, d.conexao.rotulo());
            }
        }
        Err(e) => eprintln!("{e}"),
    }
}
