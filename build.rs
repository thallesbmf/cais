//! Coloca o ícone e o manifesto dentro do .exe.
fn main() {
    println!("cargo:rerun-if-changed=recursos/cais.ico");
    println!("cargo:rerun-if-changed=recursos/cais.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("recursos/cais.ico", "1")
        .set_manifest_file("recursos/cais.manifest")
        .set("ProductName", "Cais")
        .set("FileDescription", "Cais")
        .set("OriginalFilename", "Cais.exe")
        .set("LegalCopyright", "Thalles Barros")
        .set_language(0x0416);
    if cfg!(target_os = "linux") {
        r.set_windres_path("x86_64-w64-mingw32-windres").set_ar_path("x86_64-w64-mingw32-ar");
    }
    if let Err(e) = r.compile() {
        println!("cargo:warning=sem ícone no .exe: {e}");
    }
}
