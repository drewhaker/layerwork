fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../packaging/windows/layerwork.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../packaging/windows/layerwork.ico")
            .set("ProductName", "Layerwork")
            .set("FileDescription", "Layerwork")
            .set("OriginalFilename", "layerwork.exe")
            .compile()?;
    }
    Ok(())
}
