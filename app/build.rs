fn main() {
    // estilo fixo: o padrão segue o tema escuro do Windows e some com o fundo claro do app
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent-light".into());
    slint_build::compile_with_config("ui/main.slint", cfg).expect("compilar ui/main.slint");
    // ícone e nome dentro do .exe
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon("wix/icone.ico")
            .set("ProductName", "Fechou a Conta!")
            .set("FileDescription", "Fechou a Conta!")
            .compile()
            .expect("pôr o ícone no .exe");
        println!("cargo:rerun-if-changed=wix/icone.ico");
    }
}
