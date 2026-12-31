//! Encapsulación de la API C de libmpv (`client.h`, `render.h`, `render_gl.h`).
//!
//! Toda la FFI y el código `unsafe` de libmpv viven en este archivo. La biblioteca se carga
//! dinámicamente (`libmpv-2.dll`) para no requerir enlazado estático y para poder buscar la
//! DLL junto al ejecutable.
//!
//! Invariantes de seguridad:
//! - `MpvLib` permanece cargada durante toda la vida del proceso (no se llama `FreeLibrary`).
//! - `Mpv` es una propiedad exclusiva del hilo de UI; `terminate_destroy` se llama una sola vez.
//! - `RenderContext` debe destruirse **antes** que el `Mpv` asociado (mpv lo exige).
//! - Los callbacks (`update_callback`, `wakeup`) solo reciben punteros válidos mientras el
//!   objeto correspondiente esté vivo; quien los registra garantiza esa vigencia.

#![allow(non_camel_case_types)]

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub type mpv_handle = c_void;
pub type mpv_render_context = c_void;

// ---------------------------------------------------------------- formatos / eventos

pub const MPV_FORMAT_STRING: c_int = 1;
pub const MPV_FORMAT_FLAG: c_int = 3;
pub const MPV_FORMAT_INT64: c_int = 4;
pub const MPV_FORMAT_DOUBLE: c_int = 5;

pub const MPV_EVENT_NONE: c_int = 0;
pub const MPV_EVENT_LOG_MESSAGE: c_int = 2;
pub const MPV_EVENT_START_FILE: c_int = 6;
pub const MPV_EVENT_END_FILE: c_int = 7;
pub const MPV_EVENT_FILE_LOADED: c_int = 8;
pub const MPV_EVENT_SEEK: c_int = 20;
pub const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;

pub const MPV_END_FILE_REASON_EOF: c_int = 0;
pub const MPV_END_FILE_REASON_STOP: c_int = 2;
pub const MPV_END_FILE_REASON_ERROR: c_int = 4;

// ------------------------------------------------------------- parámetros de render

pub const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
pub const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
pub const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;

pub const MPV_RENDER_API_TYPE_OPENGL: &CStr = c"opengl";

#[repr(C)]
pub struct MpvRenderParam {
    pub type_: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvOpenglInitParams {
    pub get_proc_address: Option<extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    pub get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MpvOpenglFbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

#[repr(C)]
pub struct MpvEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvEventEndFile {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

#[repr(C)]
pub struct MpvEventLogMessage {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
    pub component: *const c_char,
}

/// Eventos de mpv que la aplicación procesa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MpvEventKind {
    StartFile,
    EndFile {
        reason: c_int,
        error: c_int,
    },
    FileLoaded,
    Seek,
    PlaybackRestart,
    Log {
        prefix: String,
        level: String,
        text: String,
    },
    Other(c_int),
}

pub type WakeupCallback = extern "C" fn(*mut c_void);

// ------------------------------------------------------------------- carga dinámica

type FnCreate = unsafe extern "C" fn() -> *mut mpv_handle;
type FnInitialize = unsafe extern "C" fn(*mut mpv_handle) -> c_int;
type FnTerminateDestroy = unsafe extern "C" fn(*mut mpv_handle);
type FnSetOptionString =
    unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int;
type FnSetProperty =
    unsafe extern "C" fn(*mut mpv_handle, *const c_char, c_int, *mut c_void) -> c_int;
type FnGetProperty =
    unsafe extern "C" fn(*mut mpv_handle, *const c_char, c_int, *mut c_void) -> c_int;
type FnSetPropertyString =
    unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int;
type FnGetPropertyString = unsafe extern "C" fn(*mut mpv_handle, *const c_char) -> *mut c_char;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnCommand = unsafe extern "C" fn(*mut mpv_handle, *const *const c_char) -> c_int;
type FnWaitEvent = unsafe extern "C" fn(*mut mpv_handle, f64) -> *mut MpvEvent;
type FnSetWakeupCallback =
    unsafe extern "C" fn(*mut mpv_handle, Option<WakeupCallback>, *mut c_void);
type FnErrorString = unsafe extern "C" fn(c_int) -> *const c_char;
type FnRequestLogMessages = unsafe extern "C" fn(*mut mpv_handle, *const c_char) -> c_int;

type FnRenderCreate = unsafe extern "C" fn(
    *mut *mut mpv_render_context,
    *mut mpv_handle,
    *mut MpvRenderParam,
) -> c_int;
type FnRenderSetUpdateCallback =
    unsafe extern "C" fn(*mut mpv_render_context, Option<extern "C" fn(*mut c_void)>, *mut c_void);
type FnRenderUpdate = unsafe extern "C" fn(*mut mpv_render_context) -> u64;
type FnRenderRender = unsafe extern "C" fn(*mut mpv_render_context, *mut MpvRenderParam) -> c_int;
type FnRenderFree = unsafe extern "C" fn(*mut mpv_render_context);

pub struct MpvLib {
    _module: *mut c_void,
    pub create: FnCreate,
    pub initialize: FnInitialize,
    pub terminate_destroy: FnTerminateDestroy,
    pub set_option_string: FnSetOptionString,
    pub set_property: FnSetProperty,
    pub get_property: FnGetProperty,
    pub set_property_string: FnSetPropertyString,
    pub get_property_string: FnGetPropertyString,
    pub free: FnFree,
    pub command: FnCommand,
    pub wait_event: FnWaitEvent,
    pub set_wakeup_callback: FnSetWakeupCallback,
    pub request_log_messages: FnRequestLogMessages,
    pub error_string: FnErrorString,
    pub render_create: FnRenderCreate,
    pub render_set_update_callback: FnRenderSetUpdateCallback,
    pub render_update: FnRenderUpdate,
    pub render_render: FnRenderRender,
    pub render_free: FnRenderFree,
}

// SAFETY: los punteros son únicamente funciones de la DLL y el módulo cargado, que no se
// descarga. La sincronización la garantiza el propietario único (`Mpv`/`RenderContext`).
unsafe impl Send for MpvLib {}
unsafe impl Sync for MpvLib {}

static LIB: OnceLock<Result<Arc<MpvLib>, String>> = OnceLock::new();

fn dll_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    // `KOMA_MPV_DLL` (o el histórico `ANIMEPLAYER_MPV_DLL`) fuerza una ruta concreta.
    for var in ["KOMA_MPV_DLL", "ANIMEPLAYER_MPV_DLL"] {
        if let Ok(p) = std::env::var(var) {
            if !p.is_empty() {
                out.push(PathBuf::from(p));
                break;
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("libmpv-2.dll"));
            // Distribución: recursos/mpv junto al ejecutable.
            out.push(dir.join("mpv").join("libmpv-2.dll"));
            // Desarrollo: target/debug/koma.exe → raíz del proyecto.
            if let Some(root) = dir.parent().and_then(|p| p.parent()) {
                out.push(root.join("vendor").join("mpv").join("libmpv-2.dll"));
            }
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        out.push(
            PathBuf::from(manifest)
                .join("vendor")
                .join("mpv")
                .join("libmpv-2.dll"),
        );
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join("vendor").join("mpv").join("libmpv-2.dll"));
        out.push(cwd.join("libmpv-2.dll"));
    }
    out
}

#[cfg(windows)]
fn load_library(path: &std::path::Path) -> Result<*mut c_void, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    if !path.is_file() {
        return Err(format!("no existe {}", path.display()));
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` es una cadena UTF-16 terminada en NUL válida durante la llamada.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(format!("LoadLibraryW falló para {}", path.display()));
    }
    Ok(module as *mut c_void)
}

#[cfg(not(windows))]
fn load_library(_path: &std::path::Path) -> Result<*mut c_void, String> {
    Err("libmpv solo está soportado en Windows en esta compilación".into())
}

#[cfg(windows)]
unsafe fn resolve_symbol(module: *mut c_void, name: &str) -> Result<*const c_void, String> {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    let cname = CString::new(name).map_err(|_| "nombre de símbolo inválido".to_string())?;
    // SAFETY: `module` es un HMODULE válido y `cname` termina en NUL.
    let proc = unsafe { GetProcAddress(module as HMODULE, cname.as_ptr() as *const u8) };
    match proc {
        Some(f) => Ok(f as *const c_void),
        None => Err(format!("libmpv no exporta `{name}`")),
    }
}

#[cfg(not(windows))]
unsafe fn resolve_symbol(_module: *mut c_void, name: &str) -> Result<*const c_void, String> {
    Err(format!("símbolo no disponible: {name}"))
}

macro_rules! load_fn {
    ($module:expr, $name:literal, $ty:ty) => {{
        // SAFETY: el símbolo existe en la DLL de libmpv con la firma C declarada en client.h/render.h.
        let ptr = unsafe { resolve_symbol($module, $name)? };
        // SAFETY: `ptr` es la dirección de una función con la firma `$ty`; ambos son punteros
        // del mismo tamaño en las plataformas soportadas.
        unsafe { std::mem::transmute_copy::<*const c_void, $ty>(&ptr) }
    }};
}

fn load() -> Result<Arc<MpvLib>, String> {
    let candidates = dll_candidates();
    let mut errors = Vec::new();
    for path in candidates {
        match load_library(&path) {
            Ok(module) => {
                // `module` acaba de cargarse y exporta la API estable de libmpv; cada símbolo
                // se resuelve con `load_fn!` (que encapsula su propio bloque unsafe).
                let lib = MpvLib {
                    _module: module,
                    create: load_fn!(module, "mpv_create", FnCreate),
                    initialize: load_fn!(module, "mpv_initialize", FnInitialize),
                    terminate_destroy: load_fn!(
                        module,
                        "mpv_terminate_destroy",
                        FnTerminateDestroy
                    ),
                    set_option_string: load_fn!(module, "mpv_set_option_string", FnSetOptionString),
                    set_property: load_fn!(module, "mpv_set_property", FnSetProperty),
                    get_property: load_fn!(module, "mpv_get_property", FnGetProperty),
                    set_property_string: load_fn!(
                        module,
                        "mpv_set_property_string",
                        FnSetPropertyString
                    ),
                    get_property_string: load_fn!(
                        module,
                        "mpv_get_property_string",
                        FnGetPropertyString
                    ),
                    free: load_fn!(module, "mpv_free", FnFree),
                    command: load_fn!(module, "mpv_command", FnCommand),
                    wait_event: load_fn!(module, "mpv_wait_event", FnWaitEvent),
                    set_wakeup_callback: load_fn!(
                        module,
                        "mpv_set_wakeup_callback",
                        FnSetWakeupCallback
                    ),
                    request_log_messages: load_fn!(
                        module,
                        "mpv_request_log_messages",
                        FnRequestLogMessages
                    ),
                    error_string: load_fn!(module, "mpv_error_string", FnErrorString),
                    render_create: load_fn!(module, "mpv_render_context_create", FnRenderCreate),
                    render_set_update_callback: load_fn!(
                        module,
                        "mpv_render_context_set_update_callback",
                        FnRenderSetUpdateCallback
                    ),
                    render_update: load_fn!(module, "mpv_render_context_update", FnRenderUpdate),
                    render_render: load_fn!(module, "mpv_render_context_render", FnRenderRender),
                    render_free: load_fn!(module, "mpv_render_context_free", FnRenderFree),
                };
                return Ok(Arc::new(lib));
            }
            Err(e) => errors.push(e),
        }
    }
    Err(format!(
        "No se encontró libmpv-2.dll. Colócala junto al ejecutable de Koma. ({})",
        errors.join("; ")
    ))
}

/// Devuelve la biblioteca cargada (se intenta una sola vez por proceso).
pub fn lib() -> Result<Arc<MpvLib>, String> {
    match LIB.get_or_init(load) {
        Ok(l) => Ok(l.clone()),
        Err(e) => Err(e.clone()),
    }
}

// ------------------------------------------------------------------- handle de mpv

/// Propietario único de un `mpv_handle`. Debe destruirse en el hilo de UI.
pub struct Mpv {
    handle: *mut mpv_handle,
    lib: Arc<MpvLib>,
}

// SAFETY: `mpv_handle` es seguro de usar desde cualquier hilo según libmpv; esta app lo usa
// exclusivamente desde el hilo de UI (el `Arc` solo se comparte dentro de esa misma lógica).
unsafe impl Send for Mpv {}
// SAFETY: la API de cliente de libmpv documenta que las llamadas a `mpv_handle` son seguras
// entre hilos; además, en esta aplicación todas las llamadas se serializan en el hilo de UI.
unsafe impl Sync for Mpv {}

impl Mpv {
    pub fn new(hwdec: bool) -> Result<Self, String> {
        let lib = lib()?;
        Self::new_with_lib(lib, hwdec)
    }

    /// Crea un handle con una biblioteca ya cargada.
    pub fn new_with_lib(lib: Arc<MpvLib>, hwdec: bool) -> Result<Self, String> {
        // SAFETY: mpv_create no tiene prerequisitos y devuelve NULL si falla.
        let handle = unsafe { (lib.create)() };
        if handle.is_null() {
            return Err("mpv_create devolvió NULL".into());
        }
        let mpv = Self { handle, lib };
        let options: &[(&str, &str)] = &[
            ("config", "no"),
            ("terminal", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("osd-bar", "no"),
            ("load-scripts", "no"),
            ("vo", "libmpv"),
            ("idle", "yes"),
            ("keep-open", "no"),
            ("audio-display", "no"),
            ("autoload-files", "no"),
            ("resume-playback", "no"),
            ("save-position-on-quit", "no"),
            ("hr-seek", "yes"),
            ("ytdl", "no"),
            ("network-timeout", "15"),
            ("user-agent", crate::services::network::BROWSER_UA),
            ("hwdec", if hwdec { "auto-safe" } else { "no" }),
            ("video-sync", "audio"),
            ("msg-level", "all=no"),
        ];
        for (name, value) in options {
            if let Err(e) = mpv.set_option_string(name, value) {
                // Algunas opciones pueden no existir en builds antiguos: no son fatales.
                tracing::debug!("opción mpv {name}={value} rechazada: {e}");
            }
        }
        // SAFETY: `handle` es un mpv_handle recién creado y no inicializado.
        let rc = unsafe { (mpv.lib.initialize)(mpv.handle) };
        if rc < 0 {
            let msg = mpv.error_string(rc);
            // SAFETY: el handle no llegó a inicializarse; se libera sin usar la cola de eventos.
            unsafe { (mpv.lib.terminate_destroy)(mpv.handle) };
            return Err(format!("mpv_initialize falló: {msg}"));
        }
        Ok(mpv)
    }

    pub fn lib(&self) -> &Arc<MpvLib> {
        &self.lib
    }

    pub fn error_string(&self, code: c_int) -> String {
        // SAFETY: mpv_error_string devuelve una cadena estática válida.
        unsafe {
            let p = (self.lib.error_string)(code);
            if p.is_null() {
                format!("error mpv {code}")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    pub fn set_option_string(&self, name: &str, value: &str) -> Result<(), String> {
        let (n, v) = (cstr(name)?, cstr(value)?);
        // SAFETY: handle válido; cadenas C vivas durante la llamada.
        let rc = unsafe { (self.lib.set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) };
        if rc < 0 {
            Err(format!("{name}: {}", self.error_string(rc)))
        } else {
            Ok(())
        }
    }

    pub fn set_property_string(&self, name: &str, value: &str) -> Result<(), String> {
        let (n, v) = (cstr(name)?, cstr(value)?);
        // SAFETY: handle válido; cadenas C vivas durante la llamada.
        let rc = unsafe { (self.lib.set_property_string)(self.handle, n.as_ptr(), v.as_ptr()) };
        if rc < 0 {
            Err(format!("{name}: {}", self.error_string(rc)))
        } else {
            Ok(())
        }
    }

    pub fn get_property_string(&self, name: &str) -> Option<String> {
        let n = cstr(name).ok()?;
        // SAFETY: handle válido, nombre C vivo; el resultado debe liberarse con mpv_free.
        unsafe {
            let p = (self.lib.get_property_string)(self.handle, n.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.lib.free)(p as *mut c_void);
            Some(s)
        }
    }

    pub fn set_flag(&self, name: &str, value: bool) -> Result<(), String> {
        let n = cstr(name)?;
        let mut v: c_int = value as c_int;
        // SAFETY: MPV_FORMAT_FLAG espera un puntero a int.
        let rc = unsafe {
            (self.lib.set_property)(
                self.handle,
                n.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut v as *mut c_int).cast(),
            )
        };
        if rc < 0 {
            Err(format!("{name}: {}", self.error_string(rc)))
        } else {
            Ok(())
        }
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let n = cstr(name).ok()?;
        let mut v: c_int = 0;
        // SAFETY: MPV_FORMAT_FLAG escribe un int en `v`.
        let rc = unsafe {
            (self.lib.get_property)(
                self.handle,
                n.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut v as *mut c_int).cast(),
            )
        };
        (rc >= 0).then_some(v != 0)
    }

    pub fn set_f64(&self, name: &str, value: f64) -> Result<(), String> {
        let n = cstr(name)?;
        let mut v = value;
        // SAFETY: MPV_FORMAT_DOUBLE espera un puntero a double.
        let rc = unsafe {
            (self.lib.set_property)(
                self.handle,
                n.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut v as *mut f64).cast(),
            )
        };
        if rc < 0 {
            Err(format!("{name}: {}", self.error_string(rc)))
        } else {
            Ok(())
        }
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        let n = cstr(name).ok()?;
        let mut v: f64 = 0.0;
        // SAFETY: MPV_FORMAT_DOUBLE escribe un double en `v`.
        let rc = unsafe {
            (self.lib.get_property)(
                self.handle,
                n.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut v as *mut f64).cast(),
            )
        };
        (rc >= 0 && v.is_finite()).then_some(v)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let n = cstr(name).ok()?;
        let mut v: i64 = 0;
        // SAFETY: MPV_FORMAT_INT64 escribe un int64_t en `v`.
        let rc = unsafe {
            (self.lib.get_property)(
                self.handle,
                n.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut v as *mut i64).cast(),
            )
        };
        (rc >= 0).then_some(v)
    }

    /// Ejecuta un comando de mpv. `args[0]` es el nombre del comando.
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let cstrings: Vec<CString> = args
            .iter()
            .map(|a| cstr(a))
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: handle válido; lista de argumentos terminada en NULL y viva durante la llamada.
        let rc = unsafe { (self.lib.command)(self.handle, ptrs.as_ptr()) };
        if rc < 0 {
            Err(format!(
                "mpv {}: {}",
                args.first().copied().unwrap_or("?"),
                self.error_string(rc)
            ))
        } else {
            Ok(())
        }
    }

    /// Lee el siguiente evento sin bloquear. Devuelve `None` si no hay eventos pendientes.
    pub fn poll_event(&self) -> Option<MpvEventKind> {
        // SAFETY: timeout 0 no bloquea; el puntero devuelto es propiedad de mpv y solo se lee.
        unsafe {
            let ev = (self.lib.wait_event)(self.handle, 0.0);
            if ev.is_null() {
                return None;
            }
            let ev = &*ev;
            match ev.event_id {
                MPV_EVENT_NONE => None,
                MPV_EVENT_LOG_MESSAGE => {
                    if ev.data.is_null() {
                        Some(MpvEventKind::Other(MPV_EVENT_LOG_MESSAGE))
                    } else {
                        let lm = &*(ev.data as *const MpvEventLogMessage);
                        let s = |p: *const c_char| -> String {
                            if p.is_null() {
                                String::new()
                            } else {
                                CStr::from_ptr(p).to_string_lossy().into_owned()
                            }
                        };
                        Some(MpvEventKind::Log {
                            prefix: s(lm.prefix),
                            level: s(lm.level),
                            text: s(lm.text).trim_end().to_string(),
                        })
                    }
                }
                MPV_EVENT_START_FILE => Some(MpvEventKind::StartFile),
                MPV_EVENT_FILE_LOADED => Some(MpvEventKind::FileLoaded),
                MPV_EVENT_SEEK => Some(MpvEventKind::Seek),
                MPV_EVENT_PLAYBACK_RESTART => Some(MpvEventKind::PlaybackRestart),
                MPV_EVENT_END_FILE => {
                    let (reason, error) = if ev.data.is_null() {
                        (0, 0)
                    } else {
                        let ef = &*(ev.data as *const MpvEventEndFile);
                        (ef.reason, ef.error)
                    };
                    Some(MpvEventKind::EndFile { reason, error })
                }
                other => Some(MpvEventKind::Other(other)),
            }
        }
    }

    /// Drena todos los eventos disponibles en la cola.
    pub fn drain_events(&self) -> Vec<MpvEventKind> {
        let mut out = Vec::new();
        while let Some(e) = self.poll_event() {
            out.push(e);
            if out.len() > 256 {
                break;
            }
        }
        out
    }

    /// Solicita a mpv que emita eventos de registro a partir del nivel indicado
    /// ("no", "fatal", "error", "warn", "info", "v", "debug", "trace").
    pub fn request_log_messages(&self, level: &str) -> Result<(), String> {
        let l = cstr(level)?;
        // SAFETY: handle válido y cadena C viva durante la llamada.
        let rc = unsafe { (self.lib.request_log_messages)(self.handle, l.as_ptr()) };
        if rc < 0 {
            Err(format!(
                "mpv_request_log_messages: {}",
                self.error_string(rc)
            ))
        } else {
            Ok(())
        }
    }

    /// Registra un callback que mpv invoca (desde otro hilo) cuando hay eventos.
    ///
    /// # Safety
    /// `data` debe seguir siendo válido hasta destruir el `Mpv` (o hasta anular el callback).
    pub unsafe fn set_wakeup_callback(&self, cb: Option<WakeupCallback>, data: *mut c_void) {
        // SAFETY: el llamador garantiza la vigencia de `data`; `handle` es válido.
        unsafe { (self.lib.set_wakeup_callback)(self.handle, cb, data) };
    }

    /// Crea el contexto de render OpenGL. El llamador debe garantizar que el contexto GL
    /// actual es el de eframe durante la creación y durante cada `render`.
    pub fn create_render_context(
        &self,
        init: &mut MpvOpenglInitParams,
    ) -> Result<RenderContext, String> {
        // MPV_RENDER_PARAM_API_TYPE espera directamente un `char*` (no `char**`).
        let mut params = [
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_API_TYPE,
                data: MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (init as *mut MpvOpenglInitParams).cast(),
            },
            MpvRenderParam {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let mut raw: *mut mpv_render_context = std::ptr::null_mut();
        // SAFETY: handle inicializado; parámetros bien formados y terminados en tipo 0.
        let rc = unsafe { (self.lib.render_create)(&mut raw, self.handle, params.as_mut_ptr()) };
        if rc < 0 {
            return Err(format!(
                "mpv_render_context_create falló: {}",
                self.error_string(rc)
            ));
        }
        Ok(RenderContext {
            raw,
            lib: self.lib.clone(),
        })
    }

    /// Destruye el handle de mpv. No debe existir ningún `RenderContext` vivo asociado.
    pub fn terminate(self) {
        // SAFETY: `self` es el propietario único y se consume aquí.
        unsafe { (self.lib.terminate_destroy)(self.handle) };
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: si no se llamó a `terminate`, se destruye aquí una sola vez.
        unsafe { (self.lib.terminate_destroy)(self.handle) };
    }
}

/// Contexto de render de libmpv (Render API sobre OpenGL).
pub struct RenderContext {
    raw: *mut mpv_render_context,
    lib: Arc<MpvLib>,
}

// SAFETY: mpv_render_context debe usarse desde el hilo que posee el contexto GL; la app lo
// usa solo en el hilo de UI y en el callback de pintado de egui (mismo hilo).
unsafe impl Send for RenderContext {}

impl RenderContext {
    /// Registra el callback de nuevos fotogramas.
    ///
    /// # Safety
    /// `data` debe seguir siendo válido mientras el callback siga registrado (hasta anularlo
    /// o destruir este `RenderContext`).
    pub unsafe fn set_update_callback(
        &self,
        cb: Option<extern "C" fn(*mut c_void)>,
        data: *mut c_void,
    ) {
        // SAFETY: el llamador garantiza la vigencia de `data`; `raw` es un contexto válido.
        unsafe { (self.lib.render_set_update_callback)(self.raw, cb, data) };
    }

    /// Devuelve los flags de `mpv_render_context_update` (bit 0 = hay fotograma nuevo).
    pub fn update(&self) -> u64 {
        // SAFETY: `raw` es un contexto de render válido.
        unsafe { (self.lib.render_update)(self.raw) }
    }

    /// Renderiza el fotograma actual en el FBO indicado.
    pub fn render(&self, fbo: MpvOpenglFbo, flip_y: bool) -> Result<(), c_int> {
        let mut fbo = fbo;
        let mut flip: c_int = flip_y as c_int;
        let mut params = [
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut fbo as *mut MpvOpenglFbo).cast(),
            },
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip as *mut c_int).cast(),
            },
            MpvRenderParam {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: `raw` es válido, el FBO pertenece al contexto GL actual y los parámetros
        // están bien formados y terminados en tipo 0.
        let rc = unsafe { (self.lib.render_render)(self.raw, params.as_mut_ptr()) };
        if rc < 0 {
            Err(rc)
        } else {
            Ok(())
        }
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // SAFETY: se anula primero el callback para que mpv no lo invoque durante/después de
        // liberar el contexto; después se destruye el contexto de render.
        unsafe {
            (self.lib.render_set_update_callback)(self.raw, None, std::ptr::null_mut());
            (self.lib.render_free)(self.raw);
        }
    }
}

fn cstr(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| "cadena con byte NUL no permitida".to_string())
}
