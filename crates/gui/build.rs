fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("falha ao compilar a interface Slint");

    // Windows: ícone e dados de versão dentro do .exe (Explorer, barra de tarefas, instalador).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/windows/open-turzx.ico")
            .set("FileDescription", "open-turzx")
            .set("ProductName", "open-turzx")
            .set("LegalCopyright", "GPL-3.0-or-later");
        if let Err(e) = res.compile() {
            // Sem rc.exe/windres o app compila igual, só sem ícone.
            println!("cargo:warning=ícone do Windows não embutido: {e}");
        }
    }
}
