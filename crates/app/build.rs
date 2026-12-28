fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("la interfaz no compila");

    println!("cargo:rerun-if-changed=assets/wakerd.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/wakerd.ico").set("ProductName", "Wakerd").set("FileDescription", "Wakerd");
        res.compile().expect("no se pudieron incrustar los recursos de Windows");
    }
}
