fn main() {
    // estilo fixo: o padrão segue o tema escuro do Windows e some com o fundo claro do app
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent-light".into());
    slint_build::compile_with_config("ui/main.slint", cfg).expect("compilar ui/main.slint");
}
