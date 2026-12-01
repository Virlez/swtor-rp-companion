fn main() {
    println!("cargo:rerun-if-changed=assets/nexus.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/nexus.ico")
            .set("ProductName", "Nexus RP")
            .set("FileDescription", "Nexus RP · Compagnon RP pour SWTOR")
            .set("OriginalFilename", "Nexus.exe")
            .compile()
            .expect("Impossible d’intégrer l’icône Windows de Nexus");
    }
}
