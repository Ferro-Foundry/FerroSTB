fn main() {
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=assets/ferrostb.svg");
    println!("cargo:rerun-if-changed=assets/ferrostb.ico");

    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);

    slint_build::compile_with_config("ui/app.slint", config)
        .expect("Failed to compile ui/app.slint");

    #[cfg(windows)]
    {
        if std::path::Path::new("assets/ferrostb.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/ferrostb.ico");
            res.set("ProductName", "FerroSTB");
            res.set("FileDescription", "FerroSTB — Jio STB Provisioner & ADB Toolbox");
            res.compile().expect("Failed to embed Windows executable icon");
        }
    }
}
