fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/koma.ico");

    // Icono del ejecutable (Explorer, barra de tareas y accesos directos). Si no hay
    // herramientas de recursos de Windows disponibles, se continúa sin icono incrustado.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/koma.ico");
        if let Err(err) = res.compile() {
            println!("cargo:warning=No se pudo incrustar el icono de Koma.exe: {err}");
        }
    }
}
