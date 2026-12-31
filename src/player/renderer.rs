//! Integración OpenGL + libmpv Render API con egui.
//!
//! Flujo por fotograma:
//! 1. mpv renderiza el vídeo en un FBO propio (textura RGBA8 en GPU).
//! 2. En el `egui::PaintCallback` se compone esa textura en el framebuffer de la ventana
//!    mediante un shader trivial (sin transferencias a CPU).
//!
//! El contexto de render de mpv se crea de forma perezosa dentro del primer callback de
//! pintado, donde eframe garantiza que el contexto OpenGL de la ventana está activo.
//!
//! Invariantes:
//! - Todo el estado GL se crea y se usa en el hilo de UI (callback de pintado de egui).
//! - El `RenderContext` se destruye antes que el `Mpv`; los callbacks de mpv solo usan
//!   `egui::Context` (detrás de `Arc`) mientras el contexto de render / handle siga vivo.

use super::mpv::{Mpv, MpvOpenglFbo, MpvOpenglInitParams, RenderContext};
use glow::HasContext as _;
use parking_lot::Mutex;
use std::ffi::{c_void, CStr};
use std::os::raw::{c_char, c_int};
use std::sync::Arc;

/// Cargador de funciones GL proporcionado por eframe (`CreationContext::get_proc_address`).
pub struct GlProcLoader {
    proc: Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>,
}

extern "C" fn gl_proc_address_cb(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: `ctx` apunta a `GlProcLoader`, que sigue vivo mientras exista el RenderContext;
    // `name` es una cadena C válida proporcionada por mpv.
    unsafe {
        let loader = &*(ctx as *const GlProcLoader);
        let cname = CStr::from_ptr(name);
        (loader.proc)(cname) as *mut c_void
    }
}

extern "C" fn update_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: el puntero proviene de `Arc::as_ptr(&egui::Context)` y el Arc sigue vivo
    // mientras el RenderContext exista. `request_repaint` es seguro desde cualquier hilo.
    unsafe {
        let egui_ctx = &*(ctx as *const egui::Context);
        egui_ctx.request_repaint();
    }
}

extern "C" fn wakeup_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: el puntero proviene de `Arc::as_ptr(&egui::Context)` y el Arc sigue vivo
    // mientras el Mpv exista.
    unsafe {
        let egui_ctx = &*(ctx as *const egui::Context);
        egui_ctx.request_repaint();
    }
}

struct GlState {
    gl: Arc<glow::Context>,
    program: Option<glow::Program>,
    vao: Option<glow::VertexArray>,
    vbo: Option<glow::Buffer>,
    shader_error: Option<String>,
    gl_ready: bool,
}

impl GlState {
    fn new(gl: Arc<glow::Context>) -> Self {
        Self {
            gl,
            program: None,
            vao: None,
            vbo: None,
            shader_error: None,
            gl_ready: false,
        }
    }

    fn init(&mut self) -> Result<(), String> {
        if self.gl_ready {
            return Ok(());
        }
        if let Some(e) = &self.shader_error {
            return Err(e.clone());
        }
        let res = self.init_inner();
        match &res {
            Ok(()) => self.gl_ready = true,
            Err(e) => self.shader_error = Some(e.clone()),
        }
        res
    }

    fn init_inner(&mut self) -> Result<(), String> {
        let gl = self.gl.clone();
        let version = gl.version();
        let version_str = format!(
            "{}.{} {}",
            version.major,
            version.minor,
            if version.is_embedded { "ES" } else { "core" }
        );
        let embedded = version.is_embedded;
        let modern = embedded || (version.major, version.minor) >= (3, 3);
        let header = if embedded {
            "#version 300 es\nprecision highp float;\n"
        } else if modern {
            "#version 330 core\n"
        } else {
            "#version 130\n"
        };
        let vert = format!(
            "{header}in vec2 a_pos;\nin vec2 a_uv;\nout vec2 v_uv;\nvoid main() {{ v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }}\n"
        );
        let frag = format!(
            "{header}in vec2 v_uv;\nuniform sampler2D u_tex;\nout vec4 o_color;\nvoid main() {{ o_color = texture(u_tex, v_uv); }}\n"
        );
        // SAFETY: todas las llamadas GL se ejecutan en el hilo de UI con el contexto actual.
        unsafe {
            let program = gl.create_program().map_err(|e| e.to_string())?;
            let vs = gl
                .create_shader(glow::VERTEX_SHADER)
                .map_err(|e| e.to_string())?;
            gl.shader_source(vs, &vert);
            gl.compile_shader(vs);
            if !gl.get_shader_compile_status(vs) {
                return Err(format!(
                    "shader de vértices: {}",
                    gl.get_shader_info_log(vs)
                ));
            }
            let fs = gl
                .create_shader(glow::FRAGMENT_SHADER)
                .map_err(|e| e.to_string())?;
            gl.shader_source(fs, &frag);
            gl.compile_shader(fs);
            if !gl.get_shader_compile_status(fs) {
                return Err(format!(
                    "shader de fragmentos: {}",
                    gl.get_shader_info_log(fs)
                ));
            }
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            // Ubicaciones explícitas: si no, el enlazador puede intercambiar a_pos y a_uv.
            gl.bind_attrib_location(program, 0, "a_pos");
            gl.bind_attrib_location(program, 1, "a_uv");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(format!(
                    "enlace de shader: {}",
                    gl.get_program_info_log(program)
                ));
            }
            gl.detach_shader(program, vs);
            gl.detach_shader(program, fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);

            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            // Dos triángulos (posición NDC + UV). Con flip_y=0, la primera fila de la textura
            // del FBO (v=0) contiene la parte superior del vídeo; por eso el vértice superior
            // muestrea v=0 y el inferior v=1.
            let verts: [f32; 24] = [
                -1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, -1.0, -1.0, 0.0,
                1.0, 1.0, 1.0, 1.0, 0.0, 1.0, -1.0, 1.0, 1.0,
            ];
            let bytes: &[u8] = std::slice::from_raw_parts(
                verts.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&verts),
            );
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 16, 8);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            tracing::info!("pipeline de vídeo GL listo (OpenGL {version_str})");
            self.program = Some(program);
            self.vao = Some(vao);
            self.vbo = Some(vbo);
        }
        Ok(())
    }
}

impl Drop for GlState {
    fn drop(&mut self) {
        let gl = self.gl.clone();
        // SAFETY: los objetos GL se eliminan con el contexto de eframe aún vivo.
        unsafe {
            if let Some(p) = self.program.take() {
                gl.delete_program(p);
            }
            if let Some(v) = self.vao.take() {
                gl.delete_vertex_array(v);
            }
            if let Some(b) = self.vbo.take() {
                gl.delete_buffer(b);
            }
        }
    }
}

struct FboTarget {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    w: i32,
    h: i32,
}

/// Estado compartido entre la UI y el callback de pintado.
struct PipelineInner {
    mpv: Option<Arc<Mpv>>,
    loader: Option<Box<GlProcLoader>>,
    update_ctx: Arc<egui::Context>,
    render: Option<RenderContext>,
    render_error: Option<String>,
    gl: GlState,
    fbo: Option<FboTarget>,
    /// La UI indica si hay un vídeo activo que mpv deba pintar.
    video_active: bool,
    rendered_once: bool,
    last_error: Option<String>,
}

/// Motor de vídeo: posee el `Mpv`, el `RenderContext` (creado perezosamente) y el estado GL.
pub struct PlayerEngine {
    pipeline: Arc<Mutex<PipelineInner>>,
    mpv: Option<Arc<Mpv>>,
    wake_ctx: Option<Arc<egui::Context>>,
}

// SAFETY: el motor se usa desde el hilo de UI; los callbacks de mpv solo llaman a
// `egui::Context::request_repaint` (seguro entre hilos) con punteros válidos.
unsafe impl Send for PlayerEngine {}
unsafe impl Sync for PlayerEngine {}
// SAFETY: `PipelineInner` solo se accede a través del mutex desde el hilo de UI (UI y callback
// de pintado de egui corren en el mismo hilo); los punteros que contiene son a objetos con
// vida gestionada por el propio pipeline.
unsafe impl Send for PipelineInner {}

impl PlayerEngine {
    pub fn new(
        gl: Arc<glow::Context>,
        get_proc_address: Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>,
        egui_ctx: egui::Context,
        hwdec: bool,
    ) -> Result<Self, String> {
        let mpv = Arc::new(Mpv::new(hwdec)?);
        // Los avisos/errores de mpv se registran en el log de la aplicación.
        if let Err(e) = mpv.request_log_messages("warn") {
            tracing::debug!("no se pudieron activar los mensajes de mpv: {e}");
        }
        let wake_ctx = Arc::new(egui_ctx.clone());
        // SAFETY: `wake_ctx` es un Arc vivo mientras `self.mpv` exista; el callback solo
        // llama a `egui::Context::request_repaint` y se anula en `Drop`.
        unsafe {
            mpv.set_wakeup_callback(Some(wakeup_callback), Arc::as_ptr(&wake_ctx) as *mut c_void);
        }
        let loader = Box::new(GlProcLoader {
            proc: get_proc_address,
        });
        let pipeline = Arc::new(Mutex::new(PipelineInner {
            mpv: Some(mpv.clone()),
            loader: Some(loader),
            update_ctx: Arc::new(egui_ctx),
            render: None,
            render_error: None,
            gl: GlState::new(gl),
            fbo: None,
            video_active: false,
            rendered_once: false,
            last_error: None,
        }));
        Ok(Self {
            pipeline,
            mpv: Some(mpv),
            wake_ctx: Some(wake_ctx),
        })
    }

    /// Handle compartido de mpv (para comandos, propiedades y eventos).
    pub fn mpv(&self) -> Option<Arc<Mpv>> {
        self.mpv.clone()
    }

    /// Marca si mpv debe pintar vídeo en el próximo callback.
    pub fn set_video_active(&self, active: bool) {
        let mut p = self.pipeline.lock();
        if !active {
            p.rendered_once = false;
        }
        p.video_active = active;
    }

    pub fn last_error(&self) -> Option<String> {
        let p = self.pipeline.lock();
        p.gl.shader_error
            .clone()
            .or_else(|| p.render_error.clone())
            .or_else(|| p.last_error.clone())
    }

    /// Devuelve un callback de pintado para egui que compone el fotograma actual de mpv
    /// dentro de `rect` (rectángulo en puntos lógicos ya ajustado al aspecto del vídeo).
    pub fn make_paint_callback(&self, rect: egui::Rect) -> egui::PaintCallback {
        let pipeline = self.pipeline.clone();
        let cb = egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl().clone();
            let mut inner = pipeline.lock();
            if let Err(e) = inner.paint(info, &gl) {
                if inner.last_error.as_deref() != Some(e.as_str()) {
                    tracing::error!("error al pintar vídeo: {e}");
                    inner.last_error = Some(e);
                }
            }
        });
        egui::PaintCallback {
            rect,
            callback: Arc::new(cb),
        }
    }
}

impl Drop for PlayerEngine {
    fn drop(&mut self) {
        // 1) Destruir el contexto de render (anula su callback) antes que el handle de mpv.
        {
            let mut p = self.pipeline.lock();
            p.render.take();
            p.loader.take();
            p.mpv.take();
        }
        // 2) Quitar el callback de eventos de mpv antes de liberar su contexto de egui.
        if let Some(m) = &self.mpv {
            // SAFETY: se anula el callback (None) antes de soltar `wake_ctx`.
            unsafe { m.set_wakeup_callback(None, std::ptr::null_mut()) };
        }
        // 3) Ya no hay callbacks que puedan usar los contextos de egui.
        self.wake_ctx.take();
        // 4) Destruir mpv (Drop de Mpv al soltar el último Arc).
        self.mpv.take();
    }
}

impl PipelineInner {
    fn ensure_render_context(&mut self) -> Result<(), String> {
        if self.render.is_some() {
            return Ok(());
        }
        if let Some(e) = &self.render_error {
            return Err(e.clone());
        }
        let Some(mpv) = self.mpv.clone() else {
            return Err("handle de mpv no disponible".into());
        };
        let Some(loader) = self.loader.as_mut() else {
            return Err("cargador GL no disponible".into());
        };
        let mut init = MpvOpenglInitParams {
            get_proc_address: Some(gl_proc_address_cb),
            get_proc_address_ctx: (&mut **loader as *mut GlProcLoader).cast(),
        };
        match mpv.create_render_context(&mut init) {
            Ok(render) => {
                // SAFETY: `self.update_ctx` (Arc) vive tanto como `self.render`; el callback
                // se anula y el contexto de render se libera antes de soltar el Arc.
                unsafe {
                    render.set_update_callback(
                        Some(update_callback),
                        Arc::as_ptr(&self.update_ctx) as *mut c_void,
                    );
                }
                self.render = Some(render);
                Ok(())
            }
            Err(e) => {
                self.render_error = Some(e.clone());
                Err(e)
            }
        }
    }

    fn ensure_target(&mut self, gl: &Arc<glow::Context>, w: i32, h: i32) -> Result<(), String> {
        if let Some(f) = &self.fbo {
            if f.w == w && f.h == h {
                return Ok(());
            }
        }
        if let Some(old) = self.fbo.take() {
            // SAFETY: contexto GL actual en el hilo de UI.
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.delete_framebuffer(old.fbo);
                gl.delete_texture(old.tex);
            }
        }
        // SAFETY: contexto GL actual en el hilo de UI; textura RGBA8 + FBO completo.
        unsafe {
            let tex = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
            let fbo = gl.create_framebuffer().map_err(|e| e.to_string())?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            if status != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_framebuffer(fbo);
                gl.delete_texture(tex);
                return Err(format!("FBO incompleto (0x{status:x})"));
            }
            self.fbo = Some(FboTarget { fbo, tex, w, h });
        }
        Ok(())
    }

    fn paint(
        &mut self,
        info: egui::PaintCallbackInfo,
        gl: &Arc<glow::Context>,
    ) -> Result<(), String> {
        if self.render.is_none() && self.render_error.is_none() {
            tracing::info!("primer callback de pintado de vídeo");
        }
        // El contexto de render se crea aunque aún no haya fotograma: mpv lo necesita para
        // inicializar su salida de vídeo (vo=libmpv).
        self.gl.init()?;
        self.ensure_render_context()?;
        if !self.video_active {
            return Ok(());
        }
        let vp = info.viewport_in_pixels();
        let w = vp.width_px.clamp(2, 4096);
        let h = vp.height_px.clamp(2, 4096);
        if !self.rendered_once {
            tracing::debug!(
                "vp left={} bottom={} width={} height={} viewport_pts={:?} ppp={} screen_px={:?} fbo={}x{}",
                vp.left_px,
                vp.from_bottom_px,
                vp.width_px,
                vp.height_px,
                info.viewport,
                info.pixels_per_point,
                info.screen_size_px,
                w,
                h
            );
        }
        self.ensure_target(gl, w, h)?;
        let target = self.fbo.as_ref().expect("FBO creado");
        let (fbo_id, tex, tex_w, tex_h) = (target.fbo, target.tex, target.w, target.h);
        let program = self
            .gl
            .program
            .ok_or_else(|| "programa GL no inicializado".to_string())?;
        let vao = self
            .gl
            .vao
            .ok_or_else(|| "VAO GL no inicializado".to_string())?;
        // 1) mpv pinta el fotograma en nuestro FBO.
        if let Some(render) = &self.render {
            // SAFETY: contexto GL actual; FBO propio completo y del tamaño indicado.
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_id));
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.viewport(0, 0, tex_w, tex_h);
            }
            let params = MpvOpenglFbo {
                fbo: fbo_id.0.get() as c_int,
                w: tex_w,
                h: tex_h,
                internal_format: glow::RGBA8 as c_int,
            };
            if let Err(code) = render.render(params, false) {
                // SAFETY: se restaura el framebuffer por defecto aunque mpv falle.
                unsafe {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                }
                return Err(format!("mpv_render_context_render falló (código {code})"));
            }
            self.rendered_once = true;
        }
        // 2) Composición de la textura en el framebuffer de la ventana (viewport de egui).
        // SAFETY: mismo contexto GL; se dibuja un triángulo texturizado con nuestro programa.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.use_program(Some(program));
            gl.bind_vertex_array(Some(vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            let loc = gl.get_uniform_location(program, "u_tex");
            gl.uniform_1_i32(loc.as_ref(), 0);
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
        }
        Ok(())
    }
}

impl Drop for PipelineInner {
    fn drop(&mut self) {
        if let Some(f) = self.fbo.take() {
            let gl = self.gl.gl.clone();
            // SAFETY: mismo contexto GL, propiedad exclusiva del pipeline.
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.delete_framebuffer(f.fbo);
                gl.delete_texture(f.tex);
            }
        }
    }
}

/// Devuelve la versión de libmpv/FFmpeg cargada (para diagnóstico y ajustes).
pub fn libmpv_info() -> Option<String> {
    let lib = super::mpv::lib().ok()?;
    let mpv = Mpv::new_with_lib(lib, false).ok()?;
    let version = mpv.get_property_string("mpv-version");
    let ffmpeg = mpv.get_property_string("ffmpeg-version");
    let ff_text = match ffmpeg {
        Some(raw) => {
            let raw = raw.trim();
            let token = if let Some(rest) = raw.strip_prefix("ffmpeg version ") {
                rest.split_whitespace().next().unwrap_or(rest)
            } else {
                raw.split_whitespace().next().unwrap_or(raw)
            };
            let token = token.trim_end_matches([',', ';']);
            let token: String = token.chars().take(28).collect();
            format!("FFmpeg {token}")
        }
        None => "FFmpeg desconocido".into(),
    };
    let info = format!(
        "{} · {}",
        version.unwrap_or_else(|| "mpv desconocido".into()),
        ff_text
    );
    drop(mpv);
    Some(info)
}
