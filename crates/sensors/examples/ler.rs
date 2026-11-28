//! Mostra as leituras dos sensores a cada segundo.
//! `cargo run -p open-turzx-sensors --example ler`

fn main() {
    let mut s = open_turzx_sensors::Sensores::new();
    println!("{:#?}", s.hardware());
    for _ in 0..4 {
        let l = s.ler();
        println!("{l:#?}");
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
