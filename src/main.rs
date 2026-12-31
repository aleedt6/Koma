#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use koma::app::{self, App, APP_VERSION};
use koma::database::Database;
use koma::services::paths::AppPaths;
use std::fs::OpenOptions;
use std::sync::Mutex;
use std::time::Duration;

fn init_logging(paths: &AppPaths) {
    let _ = paths.ensure();
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.logs_dir.join("koma.log"));
    // `KOMA_LOG` (o el histórico `ANIMEPLAYER_LOG`) ajusta el filtro de tracing.
    let filter = ["KOMA_LOG", "ANIMEPLAYER_LOG"]
        .iter()
        .find_map(|name| {
            std::env::var(name)
                .ok()
                .filter(|v| !v.is_empty())
                .and_then(|v| tracing_subscriber::EnvFilter::try_new(v).ok())
        })
        .unwrap_or_else(|| tracing_subscriber::EnvFilter::new("info,wgpu=warn,naga=warn"));
    match file {
        Ok(f) => {
            let writer = Mutex::new(f);
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(writer)
                .try_init();
        }
        Err(_) => {
            let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
        }
    }
}

/// Mutex con nombre que usa el instalador (`AppMutex=KomaAppMutex` en Inno Setup) para saber
/// que Koma está en ejecución. Se mantiene vivo durante toda la vida del proceso.
#[cfg(windows)]
fn hold_instance_mutex() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "KomaAppMutex\0".encode_utf16().collect();
    // SAFETY: `name` es una cadena UTF-16 terminada en NUL y válida durante la llamada.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        None
    } else {
        Some(handle)
    }
}

fn main() -> eframe::Result<()> {
    #[cfg(windows)]
    let _instance_mutex = hold_instance_mutex();
    let paths = AppPaths::resolve();
    init_logging(&paths);
    let app_name = koma::ui::brand::NAME;
    tracing::info!(
        "{app_name} {APP_VERSION} iniciando (datos: {})",
        paths.data_dir.display()
    );

    // Tamaño de ventana recordado (se lee antes de crear la app para el ViewportBuilder).
    let cfg = Database::open(&paths.db_path)
        .map(|db| db.load_config())
        .unwrap_or_default();

    let rt = app::init_runtime();
    let icon = std::sync::Arc::new(koma::ui::brand::window_icon());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app_name)
            .with_app_id(app_name)
            .with_icon(icon)
            .with_inner_size([cfg.window_width, cfg.window_height])
            .with_min_inner_size([960.0, 600.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };

    let result = eframe::run_native(app_name, options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    if let Err(e) = &result {
        tracing::error!("eframe terminó con error: {e}");
    }
    tracing::info!("{app_name} cerrado");
    rt.shutdown_timeout(Duration::from_millis(800));
    result
}
