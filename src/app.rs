//! Estado central de la aplicación y coordinación entre UI, proveedores, SQLite,
//! imágenes y reproductor libmpv.

use crate::core::config::Config;
use crate::core::events::{AppEvent, EventBus, SearchOutcome};
use crate::database::{
    AnimeMarkContext, AnimeStateRow, CacheTable, ContinueItem, Database, EpisodeMark,
    EpisodeProgressRow, Favorite, ProgressUpdate,
};
use crate::models::{CatalogItem, DetailBundle, EpisodeRef};
use crate::player::playback::{
    AttemptAction, EpisodeContext, PlaybackState, PlayerSession, SessionSignals,
};
use crate::player::renderer::PlayerEngine;
use crate::providers::streams::rank_embeds;
use crate::providers::{CatalogQuery, ProviderHub};
use crate::services::home::{load_home, HomeData};
use crate::services::images::ImageManager;
use crate::services::network::HttpClient;
use crate::services::paths::AppPaths;
use crate::services::scoring::{provider_server_key, rank_candidates, RankPrefs};
use crate::services::search::search_unified;
use crate::ui::animations::Anim;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;

static RUNTIME_HANDLE: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Crea el runtime de Tokio (multi-hilo) y publica su handle para la aplicación.
pub fn init_runtime() -> tokio::runtime::Runtime {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_name("koma-net")
        .enable_all()
        .build()
        .expect("no se pudo crear el runtime de Tokio");
    let _ = RUNTIME_HANDLE.set(rt.handle().clone());
    rt
}

pub fn runtime_handle() -> tokio::runtime::Handle {
    RUNTIME_HANDLE
        .get()
        .cloned()
        .expect("init_runtime debe llamarse antes de crear la aplicación")
}

pub const HOME_CACHE_KEY: &str = "home:v2";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// (volumen, silencio, velocidad, subtítulos activos, pista de audio, pista de subtítulos)
type PlayerConfigSnapshot = (f64, bool, f64, bool, Option<i64>, Option<i64>);

// ------------------------------------------------------------------ navegación

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Explore,
    MyList,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Home, Tab::Explore, Tab::MyList];
    pub fn label(self) -> &'static str {
        match self {
            Tab::Home => "Inicio",
            Tab::Explore => "Explorar",
            Tab::MyList => "Mi lista",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Tab::Home => crate::ui::icons::HOME,
            Tab::Explore => crate::ui::icons::COMPASS,
            Tab::MyList => crate::ui::icons::BOOKMARK,
        }
    }
    pub fn route(self) -> Route {
        match self {
            Tab::Home => Route::Home,
            Tab::Explore => Route::Explore,
            Tab::MyList => Route::MyList,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Explore => "explore",
            Tab::MyList => "mylist",
        }
    }
    pub fn from_key(s: &str) -> Tab {
        match s {
            "explore" => Tab::Explore,
            "mylist" => Tab::MyList,
            _ => Tab::Home,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Home,
    Explore,
    MyList,
    Detail,
}

// ------------------------------------------------------------------ Inicio

#[derive(Default)]
pub struct HomeState {
    pub data: Option<Arc<HomeData>>,
    pub loading: bool,
    pub error: Option<String>,
}

// ------------------------------------------------------------------ Explorar

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterKind {
    Genre,
    Year,
    Status,
    Category,
    Order,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExploreFilters {
    pub genre: String,
    pub year: Option<i32>,
    pub status: String,
    pub category: String,
    pub order: String,
}

impl ExploreFilters {
    pub fn active_count(&self) -> usize {
        usize::from(!self.genre.is_empty())
            + usize::from(self.year.is_some())
            + usize::from(!self.status.is_empty())
            + usize::from(!self.category.is_empty())
            + usize::from(!self.order.is_empty())
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn to_query(&self, search: &str, page: u32) -> CatalogQuery {
        CatalogQuery {
            search: search.to_string(),
            genre: self.genre.clone(),
            category: self.category.clone(),
            status: self.status.clone(),
            min_year: self.year,
            max_year: self.year,
            order: if self.order.is_empty() {
                "default".into()
            } else {
                self.order.clone()
            },
            page,
        }
    }
}

pub struct ExploreState {
    pub query: String,
    pub filters: ExploreFilters,
    pub items: Vec<CatalogItem>,
    pub loaded_page: u32,
    pub total_pages: u32,
    pub total_results: u32,
    pub has_next: bool,
    pub loading: bool,
    pub loading_more: bool,
    pub error: Option<String>,
    pub load_more_error: Option<String>,
    pub request_id: u64,
    pub pending: bool,
    pub pending_since: f64,
    pub focus_search: bool,
    pub open_filter: Option<FilterKind>,
    pub scroll_reset: bool,
    pub initialized: bool,
}

impl Default for ExploreState {
    fn default() -> Self {
        Self {
            query: String::new(),
            filters: ExploreFilters::default(),
            items: Vec::new(),
            loaded_page: 0,
            total_pages: 0,
            total_results: 0,
            has_next: false,
            loading: false,
            loading_more: false,
            error: None,
            load_more_error: None,
            request_id: 0,
            pending: false,
            pending_since: 0.0,
            focus_search: false,
            open_filter: None,
            scroll_reset: false,
            initialized: false,
        }
    }
}

impl ExploreState {
    pub fn schedule(&mut self, now: f64) {
        self.pending = true;
        self.pending_since = now;
    }
}

// ------------------------------------------------------------------ Ficha

pub struct DetailState {
    pub slug: String,
    pub origin: Tab,
    pub bundle: Option<Arc<DetailBundle>>,
    pub episodes: Vec<EpisodeRef>,
    pub loading: bool,
    pub error: Option<String>,
    pub request_id: u64,
    pub favorite: bool,
    pub desc_expanded: bool,
    pub progress: HashMap<i32, EpisodeProgressRow>,
    pub state: Option<AnimeStateRow>,
    pub season_open: bool,
    pub scroll_reset: bool,
}

impl DetailState {
    pub fn new(slug: &str, origin: Tab, request_id: u64) -> Self {
        Self {
            slug: slug.to_string(),
            origin,
            bundle: None,
            episodes: Vec::new(),
            loading: true,
            error: None,
            request_id,
            favorite: false,
            desc_expanded: false,
            progress: HashMap::new(),
            state: None,
            season_open: false,
            scroll_reset: true,
        }
    }

    pub fn set_bundle(&mut self, bundle: DetailBundle) {
        self.episodes = bundle.detail.sorted_episodes();
        self.bundle = Some(Arc::new(bundle));
        self.error = None;
    }

    pub fn refresh_db(&mut self, db: &Database) {
        let Some(b) = &self.bundle else {
            self.progress.clear();
            self.state = None;
            self.favorite = false;
            return;
        };
        let id = b.detail.id;
        self.favorite = db.is_favorite(id);
        self.progress = db.episode_progress_all(id);
        self.state = db.anime_state(id);
    }

    /// Próximo episodio a reproducir: continúa donde se dejó o pasa al siguiente si el
    /// último episodio visto terminó.
    pub fn continue_target(&self) -> Option<i32> {
        let first = self.episodes.first()?.number;
        let Some(state) = &self.state else {
            return Some(first);
        };
        let Some(last) = state.last_episode else {
            return Some(first);
        };
        let Some(pos) = self.episodes.iter().position(|e| e.number == last) else {
            return Some(first);
        };
        let ep = &self.episodes[pos];
        let prog = self.progress.get(&ep.number);
        let finished = prog
            .map(|p| p.watched || (p.duration > 0.0 && p.position >= p.duration * 0.9))
            .unwrap_or(false);
        if finished {
            self.episodes
                .get(pos + 1)
                .map(|e| e.number)
                .or(Some(ep.number))
        } else {
            Some(ep.number)
        }
    }

    /// Etiqueta honesta del botón principal ("Reproducir", "Continuar · Episodio N",
    /// "Ver de nuevo"). Solo dice "Continuar" si de verdad se reanudará una posición
    /// guardada o si se pasa al siguiente episodio tras terminar el anterior.
    pub fn primary_action_label(&self, resume_threshold: f64) -> String {
        if self.bundle.is_none() {
            return "Reproducir".into();
        }
        if self.episodes.is_empty() {
            return "Sin episodios".into();
        }
        let Some(st) = &self.state else {
            return "Reproducir".into();
        };
        if st.completed {
            return "Ver de nuevo".into();
        }
        let Some(last) = st.last_episode else {
            return "Reproducir".into();
        };
        let target = self.continue_target().unwrap_or(last);
        if target != last {
            return format!("Continuar · Episodio {target}");
        }
        let resumable = self
            .progress
            .get(&target)
            .map(|p| !p.watched && p.position >= resume_threshold.max(1.0))
            .unwrap_or(false);
        if resumable {
            format!("Continuar · Episodio {target}")
        } else {
            format!("Reproducir · Episodio {target}")
        }
    }
}

// ------------------------------------------------------------------ Mi lista

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MyTab {
    Saved,
    InProgress,
    Finished,
}

impl MyTab {
    pub fn label(self) -> &'static str {
        match self {
            MyTab::Saved => "Guardados",
            MyTab::InProgress => "En progreso",
            MyTab::Finished => "Finalizados",
        }
    }
}

#[derive(Default)]
pub struct MyListState {
    pub tab: Option<MyTab>,
    pub favorites: Vec<Favorite>,
    pub in_progress: Vec<AnimeStateRow>,
    pub finished: Vec<AnimeStateRow>,
    pub continue_items: Vec<ContinueItem>,
    pub dirty: bool,
}

// ------------------------------------------------------------------ Reproductor

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerMenu {
    Settings,
}

/// Indicador temporal superpuesto en el reproductor (solo uno a la vez).
#[derive(Debug, Clone)]
pub enum PlayerOsd {
    /// OSD de volumen: icono, barra animada y porcentaje. No muestra los controles.
    Volume {
        value: f32,
        muted: bool,
        started: f64,
        /// Valor mostrado por la barra (animación suave hacia `value`).
        bar: Anim,
    },
    /// Aviso breve con icono (salto ±5 s, subtítulos, salto de opening…).
    Hint {
        icon: Option<&'static str>,
        text: String,
        started: f64,
    },
}

pub struct PlayerUiState {
    pub session: PlayerSession,
    pub episode_numbers: Vec<i32>,
    pub controls: Anim,
    pub last_activity: f64,
    pub menu: Option<PlayerMenu>,
    pub menu_anchor: Option<egui::Rect>,
    pub pointer_on_controls: bool,
    pub top_rect: Option<egui::Rect>,
    pub bottom_rect: Option<egui::Rect>,
    pub seek_drag: Option<f64>,
    pub seek_hover: Option<f64>,
    pub osd: Option<PlayerOsd>,
    pub pending_click_at: Option<f64>,
    /// Acumuladores de rueda del ratón (líneas y puntos) para no multiplicar una muesca.
    pub wheel_line_accum: f32,
    pub wheel_point_accum: f32,
    /// Animaciones de entrada/salida de los componentes flotantes.
    pub skip_anim: Anim,
    pub next_anim: Anim,
    /// Último nivel de volumen mostrado (para animar la barra del OSD desde ahí).
    pub last_volume_level: f32,
    /// Medición local del tiempo hasta el primer fotograma y de buffering.
    pub video_load_started: Option<Instant>,
    pub video_stats_recorded: bool,
    pub buffering_started: Option<Instant>,
}

impl PlayerUiState {
    pub fn new(session: PlayerSession, episode_numbers: Vec<i32>, now: f64) -> Self {
        let last_volume_level = session.volume as f32;
        Self {
            last_volume_level,
            session,
            episode_numbers,
            controls: Anim::new(1.0),
            last_activity: now,
            menu: None,
            menu_anchor: None,
            pointer_on_controls: false,
            top_rect: None,
            bottom_rect: None,
            seek_drag: None,
            seek_hover: None,
            osd: None,
            pending_click_at: None,
            wheel_line_accum: 0.0,
            wheel_point_accum: 0.0,
            skip_anim: Anim::new(0.0),
            next_anim: Anim::new(0.0),
            video_load_started: None,
            video_stats_recorded: false,
            buffering_started: None,
        }
    }
}

/// Crea o actualiza el OSD de volumen. Un nuevo cambio reinicia el tiempo de visibilidad y
/// la barra se anima hacia el nuevo nivel; el indicador es siempre el mismo (no se apilan).
pub fn update_volume_osd(
    osd: &mut Option<PlayerOsd>,
    last_level: &mut f32,
    value: f32,
    muted: bool,
    now: f64,
    reduced: bool,
) {
    match osd {
        Some(PlayerOsd::Volume {
            value: v,
            muted: m,
            started,
            bar,
        }) => {
            if (*v - value).abs() > 0.01 {
                bar.animate_to(
                    value,
                    now,
                    0.14,
                    crate::ui::animations::Easing::EaseOut,
                    reduced,
                );
            }
            *v = value;
            *m = muted;
            *started = now;
        }
        _ => {
            let mut bar = Anim::new(*last_level);
            bar.animate_to(
                value,
                now,
                0.14,
                crate::ui::animations::Easing::EaseOut,
                reduced,
            );
            *osd = Some(PlayerOsd::Volume {
                value,
                muted,
                started: now,
                bar,
            });
        }
    }
    *last_level = value;
}

/// Estado de precarga de los metadatos (embeds) del siguiente episodio.
#[derive(Default)]
pub struct PreloadState {
    pub attempted: Option<(String, i32)>,
    pub ready: Option<PreloadedSources>,
}

#[derive(Debug, Clone)]
pub struct PreloadedSources {
    pub slug: String,
    pub episode: i32,
    pub embeds: Vec<crate::models::Embed>,
}

// ------------------------------------------------------------------ Actualizaciones

/// Estado de la comprobación / instalación de actualizaciones (GitHub Releases).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Sin noticias: aún no se ha comprobado o la comprobación silenciosa falló.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Hay una versión más nueva publicada y verificable.
    Available(crate::services::update::UpdateInfo),
    Downloading {
        done: u64,
        total: u64,
    },
    /// Instalador verificado y lanzado; la app se está cerrando.
    Installing,
    Error(String),
}

#[derive(Debug, Default)]
pub struct UpdateState {
    pub status: UpdateStatus,
    /// Ya se hizo la comprobación automática de esta sesión.
    pub auto_checked: bool,
}

// ------------------------------------------------------------------ Toast / Shell

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub started: f64,
}

pub struct ShellUi {
    pub nav_x: Anim,
    pub nav_w: Anim,
    pub nav_tab: Option<Tab>,
    pub nav_rects: [egui::Rect; 3],
}

impl Default for ShellUi {
    fn default() -> Self {
        Self {
            nav_x: Anim::new(0.0),
            nav_w: Anim::new(0.0),
            nav_tab: None,
            nav_rects: [egui::Rect::NOTHING; 3],
        }
    }
}

// ------------------------------------------------------------------ App

pub struct App {
    pub ctx: egui::Context,
    /// Textura de la marca «K» de Koma para la barra de navegación.
    pub brand_mark: egui::TextureHandle,
    pub rt: tokio::runtime::Handle,
    pub db: Arc<Database>,
    pub paths: AppPaths,
    pub cfg: Config,
    pub providers: ProviderHub,
    pub bus: EventBus,
    pub events: UnboundedReceiver<AppEvent>,
    pub images: ImageManager,
    pub engine: Option<Arc<PlayerEngine>>,
    pub engine_error: Option<String>,

    pub tab: Tab,
    pub route: Route,
    pub home: HomeState,
    pub explore: ExploreState,
    pub detail: Option<DetailState>,
    pub mylist: MyListState,
    pub player: Option<PlayerUiState>,
    pub settings_open: bool,
    pub cache_note: Option<String>,
    pub toast: Option<Toast>,
    pub fullscreen: bool,
    pub external_play_pending: Option<(String, i32)>,
    pub shell: ShellUi,
    pub request_counter: u64,
    pub session_counter: u64,
    pub screenshot_counter: u32,
    pub db_error: Option<String>,
    pub last_frame_time: f64,
    /// Tarea vigente de consulta de AniSkip (se cancela al cambiar de episodio o salir).
    pub skip_task: Option<tokio::task::JoinHandle<()>>,
    /// Precarga de embeds del siguiente episodio durante la cuenta atrás.
    pub preload: PreloadState,
    /// Comprobación e instalación de actualizaciones.
    pub update: UpdateState,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let paths = AppPaths::resolve();
        if let Err(e) = paths.ensure() {
            tracing::error!("no se pudieron crear los directorios de datos: {e}");
        }
        let (db, db_error) = match Database::open(&paths.db_path) {
            Ok(db) => (Arc::new(db), None),
            Err(e) => {
                tracing::error!("no se pudo abrir SQLite ({}): {e}", paths.db_path.display());
                (
                    Arc::new(Database::open_in_memory().expect("SQLite en memoria")),
                    Some(
                        "No se pudo abrir la base de datos. El progreso no se guardará en disco."
                            .to_string(),
                    ),
                )
            }
        };
        let cfg = db.load_config();
        let ctx = cc.egui_ctx.clone();
        crate::ui::install(&ctx);
        crate::ui::set_reduced_motion(&ctx, cfg.reduced_motion);
        let brand_mark = crate::ui::brand::load_mark_texture(&ctx);

        let rt = runtime_handle();
        let http = HttpClient::new();
        let providers = ProviderHub::new(http.clone());
        let (bus, events) = EventBus::new(ctx.clone());
        let images = ImageManager::new(
            paths.clone(),
            rt.clone(),
            cfg.image_cache_mb,
            cfg.max_downloads,
        );

        // Motor de vídeo (libmpv + OpenGL). Si falla, la app sigue funcionando para el catálogo.
        // El detalle técnico va al registro; la interfaz muestra un mensaje comprensible.
        let (engine, engine_detail) = match (&cc.gl, &cc.get_proc_address) {
            (Some(gl), Some(proc)) => {
                match PlayerEngine::new(gl.clone(), proc.clone(), ctx.clone(), cfg.hwdec) {
                    Ok(e) => (Some(Arc::new(e)), None),
                    Err(e) => (None, Some(e)),
                }
            }
            _ => (
                None,
                Some("eframe no proporcionó un contexto OpenGL".into()),
            ),
        };
        if let Some(detail) = &engine_detail {
            tracing::error!("motor de vídeo no disponible: {detail}");
        }
        let engine_error = engine_detail.map(|_| {
            "No se pudo iniciar el reproductor de vídeo. Reinstala Koma para restaurar sus componentes."
                .to_string()
        });
        if engine.is_some() {
            if let Some(info) = crate::player::renderer::libmpv_info() {
                tracing::info!("motor de vídeo: {info}");
            }
        }

        // Caché de Inicio (se muestra al instante y se refresca en segundo plano).
        let cached_home = db
            .cache_get(CacheTable::Catalog, HOME_CACHE_KEY, None)
            .and_then(|s| serde_json::from_str::<HomeData>(&s).ok());

        let tab = Tab::from_key(&cfg.last_section);
        let home = HomeState {
            data: cached_home.map(Arc::new),
            loading: true,
            error: None,
        };
        let mut app = Self {
            ctx,
            brand_mark,
            rt,
            db,
            paths,
            cfg,
            providers,
            bus,
            events,
            images,
            engine,
            engine_error,
            tab,
            route: tab.route(),
            home,
            explore: ExploreState::default(),
            detail: None,
            mylist: MyListState::default(),
            player: None,
            settings_open: false,
            cache_note: None,
            toast: None,
            fullscreen: false,
            external_play_pending: None,
            shell: ShellUi::default(),
            request_counter: 0,
            session_counter: 0,
            screenshot_counter: 0,
            db_error,
            last_frame_time: 0.0,
            skip_task: None,
            preload: PreloadState::default(),
            update: UpdateState::default(),
        };
        if let Some(err) = app.db_error.clone() {
            app.toast(err, ToastKind::Error);
        }
        tracing::info!(
            "Koma listo: sección inicial {:?}, motor libmpv: {}",
            app.tab,
            if app.engine.is_some() {
                "creado"
            } else {
                "no disponible"
            }
        );
        app.spawn_home();
        let db_identity = app.db.clone();
        app.rt.spawn(async move {
            match crate::services::identity::sync_identity_cache(&http, &db_identity).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("correspondencias Fribb actualizadas: {n} entradas"),
                Err(e) => tracing::debug!("correspondencias Fribb no disponibles: {e}"),
            }
        });
        let stremio = app.providers.stremio.clone();
        app.rt.spawn(async move {
            match stremio.fetch_manifest().await {
                Ok(m) => tracing::info!(
                    "addon Stremio: {} v{} ({} catálogos)",
                    m.name,
                    m.version,
                    m.catalogs.len()
                ),
                Err(e) => tracing::debug!("manifest del addon Stremio no disponible: {e}"),
            }
        });
        app
    }

    pub fn next_request(&mut self) -> u64 {
        self.request_counter += 1;
        self.request_counter
    }

    // --------------------------------------------------- actualizaciones

    /// Comprueba en segundo plano si hay una versión nueva publicada en GitHub Releases.
    /// Nunca bloquea la UI; los errores solo se muestran si la comprobación fue manual.
    pub fn check_updates(&mut self, manual: bool) {
        if matches!(
            self.update.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. } | UpdateStatus::Installing
        ) {
            return;
        }
        self.update.status = UpdateStatus::Checking;
        let http = crate::services::network::HttpClient::new();
        let bus = self.bus.clone();
        self.rt.spawn(async move {
            let result = match crate::services::update::fetch_latest_release(&http).await {
                Ok(release) => crate::services::update::evaluate_release(&release, APP_VERSION),
                Err(e) => Err(crate::services::update::describe_check_error(&e)),
            };
            bus.send(AppEvent::UpdateChecked { manual, result });
        });
    }

    /// Descarga el instalador de la actualización disponible y lo verifica (SHA-256).
    pub fn install_update(&mut self) {
        let UpdateStatus::Available(info) = self.update.status.clone() else {
            return;
        };
        self.update.status = UpdateStatus::Downloading {
            done: 0,
            total: info.installer_size,
        };
        let http = crate::services::network::HttpClient::new();
        let bus = self.bus.clone();
        let dir = self.update_dir();
        self.rt.spawn(async move {
            let progress_bus = bus.clone();
            let result = crate::services::update::download_installer(
                &http,
                &info,
                &dir,
                move |done, total| {
                    progress_bus.send(AppEvent::UpdateProgress { done, total });
                },
            )
            .await;
            bus.send(AppEvent::UpdateReady { result });
        });
        self.ctx.request_repaint();
    }

    /// Carpeta donde se guardan los instaladores descargados (`…\updates` junto a la caché).
    fn update_dir(&self) -> std::path::PathBuf {
        self.paths
            .cache_dir
            .parent()
            .map(|p| p.join("updates"))
            .unwrap_or_else(|| self.paths.cache_dir.join("updates"))
    }

    // ------------------------------------------------------------- toasts

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        let now = self.ctx.input(|i| i.time);
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            started: now,
        });
        self.ctx.request_repaint();
    }

    // ------------------------------------------------------- navegación

    pub fn go_tab(&mut self, tab: Tab) {
        tracing::debug!("navegando a pestaña {:?}", tab);
        self.tab = tab;
        self.route = tab.route();
        if self.cfg.last_section != tab.key() {
            self.cfg.last_section = tab.key().to_string();
            let _ = self.db.set_setting("last_section", tab.key());
        }
        if tab == Tab::MyList {
            self.mylist.dirty = true;
        }
        if tab == Tab::Explore && !self.explore.initialized {
            self.explore.initialized = true;
            self.spawn_explore(true);
        }
        let key = egui::Id::unique(("screen_anim", tab.key()));
        crate::ui::animations::restart_appear(&self.ctx, key, self.cfg.reduced_motion);
        self.ctx.request_repaint();
    }

    pub fn open_explore_with(&mut self, filters: ExploreFilters) {
        self.explore.query.clear();
        self.explore.filters = filters;
        self.explore.initialized = true;
        self.explore.open_filter = None;
        self.spawn_explore(true);
        self.go_tab(Tab::Explore);
    }

    pub fn focus_explore_search(&mut self) {
        self.tab = Tab::Explore;
        self.route = Route::Explore;
        self.explore.focus_search = true;
        if !self.explore.initialized {
            self.explore.initialized = true;
            self.spawn_explore(true);
        }
        self.ctx.request_repaint();
    }

    pub fn close_detail(&mut self) {
        self.detail = None;
        self.route = self.tab.route();
        self.ctx.request_repaint();
    }

    // --------------------------------------------------------- Inicio

    pub fn spawn_home(&mut self) {
        self.home.loading = true;
        let providers = self.providers.clone();
        let db = self.db.clone();
        let bus = self.bus.clone();
        self.rt.spawn(async move {
            let result = load_home(&providers, &db).await.map_err(|e| e.to_string());
            bus.send(AppEvent::Home { result });
        });
    }

    // ------------------------------------------------------- Explorar

    pub fn spawn_explore(&mut self, reset: bool) {
        let text = self.explore.query.trim().to_string();
        let filters = self.explore.filters.clone();
        let page = if reset {
            1
        } else {
            self.explore.loaded_page + 1
        };
        let any_filter = filters.active_count() > 0;
        let combined = !text.is_empty() && !any_filter && page == 1;
        let genre_only = page == 1 && filters.active_count() == 1 && !filters.genre.is_empty();
        let plain_catalog = page == 1 && text.is_empty() && !any_filter;
        let genre_slug = filters.genre.clone();
        let query = filters.to_query(&text, page);
        let rid = self.next_request();
        self.explore.request_id = rid;
        self.explore.pending = false;
        if reset {
            self.explore.loading = true;
            self.explore.loading_more = false;
            self.explore.error = None;
            self.explore.load_more_error = None;
            self.explore.scroll_reset = true;
            self.explore.has_next = false;
            self.explore.loaded_page = 1;
        } else {
            self.explore.loading_more = true;
            self.explore.load_more_error = None;
        }
        let providers = self.providers.clone();
        let db = self.db.clone();
        let bus = self.bus.clone();
        self.rt.spawn(async move {
            let result: Result<SearchOutcome, String> = if combined {
                search_unified(&providers, &db, &text)
                    .await
                    .map_err(|e| e.to_string())
            } else if genre_only || plain_catalog {
                let addon_fut = async {
                    if plain_catalog {
                        crate::services::aggregator::onair_all(&providers.stremio, &db).await
                    } else {
                        crate::services::aggregator::genre_all(&providers.stremio, &db, &genre_slug)
                            .await
                    }
                };
                let (native, addon) =
                    tokio::join!(providers.catalog.catalog_page(&query), addon_fut);
                match native {
                    Ok(native_page) => {
                        let native_total = native_page.total_results;
                        let native_len = native_page.media.len() as u32;
                        let media = crate::providers::stremio::merge_catalog_items(vec![
                            native_page.media.clone(),
                            addon,
                        ]);
                        let added = (media.len() as u32).saturating_sub(native_len);
                        let total_results = if plain_catalog {
                            native_total.saturating_add(added)
                        } else {
                            native_total.max(media.len() as u32)
                        };
                        Ok(SearchOutcome {
                            page: crate::models::SearchPage {
                                media,
                                total_results,
                                ..native_page
                            },
                            links: vec![],
                        })
                    }
                    Err(err) => {
                        if addon.is_empty() {
                            Err(err.to_string())
                        } else {
                            let total_results = addon.len() as u32;
                            Ok(SearchOutcome {
                                page: crate::models::SearchPage {
                                    current_page: 1,
                                    has_next_page: false,
                                    previous_page: None,
                                    next_page: None,
                                    total_pages: 1,
                                    total_results,
                                    media: addon,
                                },
                                links: vec![],
                            })
                        }
                    }
                }
            } else {
                providers
                    .catalog
                    .catalog_page(&query)
                    .await
                    .map(|page| SearchOutcome {
                        page,
                        links: vec![],
                    })
                    .map_err(|e| e.to_string())
            };
            bus.send(AppEvent::Catalog {
                request_id: rid,
                page,
                append: !reset,
                result,
            });
        });
        self.ctx.request_repaint();
    }

    // ----------------------------------------------------------- Ficha

    pub fn open_detail(&mut self, slug: &str) {
        if self.route == Route::Detail {
            if let Some(d) = &self.detail {
                if d.slug == slug {
                    return;
                }
            }
        }
        let origin = self.tab;
        let rid = self.next_request();
        let mut st = DetailState::new(slug, origin, rid);

        // 1) ¿Está ya en el héroe de Inicio?
        let hero_bundle = self
            .home
            .data
            .as_ref()
            .and_then(|h| h.hero.as_ref())
            .filter(|h| h.detail.slug == slug)
            .cloned();
        // 2) ¿Hay ficha en caché local?
        let cached = hero_bundle.or_else(|| {
            self.db
                .cache_get(CacheTable::Metadata, &format!("detail:{slug}"), None)
                .and_then(|s| serde_json::from_str::<DetailBundle>(&s).ok())
        });
        if let Some(b) = cached {
            st.set_bundle(b);
            st.loading = true; // se refresca en segundo plano sin bloquear la vista
            st.refresh_db(&self.db);
        }
        st.scroll_reset = true;
        self.detail = Some(st);
        self.route = Route::Detail;
        let key = egui::Id::unique("screen_anim_detail");
        crate::ui::animations::restart_appear(&self.ctx, key, self.cfg.reduced_motion);
        self.spawn_detail(slug, rid);
        self.ctx.request_repaint();
    }

    pub fn spawn_detail(&mut self, slug: &str, request_id: u64) {
        let providers = self.providers.clone();
        let bus = self.bus.clone();
        let db = self.db.clone();
        let slug_owned = slug.to_string();
        self.rt.spawn(async move {
            let result: Result<DetailBundle, String> =
                if crate::providers::stremio::is_external_slug(&slug_owned) {
                    crate::services::aggregator::provider_detail(&providers, &db, &slug_owned).await
                } else {
                    match providers.episodes.detail(&slug_owned).await {
                        Ok(mut detail) => {
                            let detail_for_meta = detail.clone();
                            let meta_fut = async {
                                match providers.metadata.metadata_for(&detail_for_meta).await {
                                    Ok(m) => m,
                                    Err(e) => {
                                        tracing::debug!(
                                            "metadatos no disponibles para {slug_owned}: {e}"
                                        );
                                        None
                                    }
                                }
                            };
                            let (meta, ()) = tokio::join!(meta_fut, async {
                                crate::services::aggregator::enrich_native_detail(
                                    &providers.stremio,
                                    &db,
                                    &mut detail,
                                )
                                .await;
                            });
                            Ok(DetailBundle { detail, meta })
                        }
                        Err(e) => Err(e.to_string()),
                    }
                };
            bus.send(AppEvent::Detail {
                request_id,
                slug: slug_owned,
                result,
            });
        });
    }

    /// Ficha ya cargada (p. ej. desde caché o héroe) usada como estado de detalle actual.
    pub fn install_detail_bundle(&mut self, slug: &str, bundle: DetailBundle) {
        let rid = self.next_request();
        let origin = self.tab;
        let mut st = DetailState::new(slug, origin, rid);
        st.set_bundle(bundle);
        st.loading = false;
        st.refresh_db(&self.db);
        self.detail = Some(st);
        self.route = Route::Detail;
    }

    pub fn toggle_favorite(&mut self) {
        let Some(st) = self.detail.as_mut() else {
            return;
        };
        let Some(b) = &st.bundle else {
            return;
        };
        let fav = Favorite {
            anime_id: b.detail.id,
            slug: b.detail.slug.clone(),
            title: b.detail.title.clone(),
            cover: b.best_cover().to_string(),
            kind: b.detail.kind.clone(),
            synopsis: b.detail.synopsis.clone(),
            year: b.detail.year,
            added_at: 0,
        };
        let title = b.detail.title.clone();
        match self.db.toggle_favorite(&fav) {
            Ok(saved) => {
                st.favorite = saved;
                self.mylist.dirty = true;
                self.toast(
                    if saved {
                        format!("«{title}» añadido a Mi lista")
                    } else {
                        format!("«{title}» quitado de Mi lista")
                    },
                    ToastKind::Info,
                );
            }
            Err(e) => {
                tracing::error!("no se pudo actualizar Mi lista: {e}");
                self.toast(
                    "No se pudo actualizar Mi lista. Inténtalo de nuevo.",
                    ToastKind::Error,
                );
            }
        }
    }

    // -------------------------------------------------- progreso manual

    /// Marca o desmarca como vistos los episodios indicados de la ficha abierta. Devuelve
    /// cuántos episodios se actualizaron.
    fn set_detail_episodes_watched(
        &mut self,
        numbers: &[i32],
        watched: bool,
    ) -> Result<usize, String> {
        let Some(st) = self.detail.as_mut() else {
            return Err("No hay ninguna ficha abierta.".into());
        };
        let Some(b) = &st.bundle else {
            return Err("La ficha aún no está cargada.".into());
        };
        let detail = &b.detail;
        let ctx = AnimeMarkContext {
            anime_id: detail.id,
            slug: detail.slug.clone(),
            title: detail.title.clone(),
            cover: b.best_cover().to_string(),
            kind: detail.kind.clone(),
            year: detail.year,
            episode_count: st.episodes.len() as i32,
        };
        let marks: Vec<EpisodeMark> = st
            .episodes
            .iter()
            .filter(|e| numbers.contains(&e.number))
            .map(|e| EpisodeMark {
                episode: e.number,
                title: e.title.clone(),
                thumbnail: e.thumbnail.clone(),
                duration: st
                    .progress
                    .get(&e.number)
                    .map(|p| p.duration)
                    .unwrap_or(0.0),
            })
            .collect();
        if marks.is_empty() {
            return Ok(0);
        }
        self.db
            .set_episodes_watched(&ctx, &marks, watched)
            .map_err(|e| e.to_string())?;
        let count = marks.len();
        st.refresh_db(&self.db);
        self.mylist.dirty = true;
        Ok(count)
    }

    /// Alterna visto / no visto en un episodio de la ficha abierta.
    pub fn toggle_detail_episode_watched(&mut self, episode: i32) {
        let watched_now = self
            .detail
            .as_ref()
            .and_then(|st| st.progress.get(&episode))
            .map(|p| p.watched)
            .unwrap_or(false);
        if let Err(e) = self.set_detail_episodes_watched(&[episode], !watched_now) {
            tracing::error!("no se pudo actualizar el episodio: {e}");
            self.toast(
                "No se pudo actualizar el episodio. Inténtalo de nuevo.",
                ToastKind::Error,
            );
        }
    }

    /// Marca o desmarca como vistos todos los episodios de la temporada abierta en la ficha.
    pub fn set_detail_season_watched(&mut self, watched: bool) {
        let numbers: Vec<i32> = self
            .detail
            .as_ref()
            .map(|st| st.episodes.iter().map(|e| e.number).collect())
            .unwrap_or_default();
        match self.set_detail_episodes_watched(&numbers, watched) {
            Ok(n) if n > 0 => {
                let count = crate::ui::components::episodes_count_label(n as i32);
                let msg = if watched {
                    format!("Temporada marcada como vista · {count}")
                } else {
                    format!("Temporada desmarcada · {count}")
                };
                self.toast(msg, ToastKind::Info);
            }
            Ok(_) => {}
            Err(e) => {
                tracing::error!("no se pudo actualizar la temporada: {e}");
                self.toast(
                    "No se pudo actualizar la temporada. Inténtalo de nuevo.",
                    ToastKind::Error,
                );
            }
        }
    }

    /// Reproduce el episodio indicado de la ficha abierta.
    pub fn play_from_detail(&mut self, episode: i32) {
        let Some(st) = &self.detail else {
            return;
        };
        let Some(bundle) = st.bundle.as_ref().map(|b| (**b).clone()) else {
            return;
        };
        let progress = st.progress.get(&episode).cloned();
        self.start_episode_with(bundle, episode, progress);
    }

    // ---------------------------------------------------- Reproductor

    fn episode_context_from_bundle(
        bundle: &DetailBundle,
        episode: i32,
        progress: Option<EpisodeProgressRow>,
    ) -> Option<EpisodeContext> {
        let detail = &bundle.detail;
        let sorted = detail.sorted_episodes();
        let ep = sorted.iter().find(|e| e.number == episode)?;
        let generic = format!("episodio {episode}");
        let episode_title = ep
            .title
            .clone()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && t.to_lowercase() != generic);
        let thumbnail = if ep.thumbnail.is_empty() {
            format!(
                "https://cdn.animeav1.com/screenshots/{}/{}.jpg",
                detail.id, episode
            )
        } else {
            ep.thumbnail.clone()
        };
        let (resume_position, saved_duration) = match &progress {
            Some(p) if !p.watched => (p.position, p.duration),
            _ => (0.0, 0.0),
        };
        Some(EpisodeContext {
            anime_id: detail.id,
            slug: detail.slug.clone(),
            title: detail.title.clone(),
            cover: bundle.best_cover().to_string(),
            kind: detail.kind.clone(),
            year: detail.year,
            episode,
            episode_title,
            episode_count: sorted.len() as i32,
            thumbnail,
            resume_position,
            saved_duration,
            mal_id: detail.mal_id,
            // Solo se usa el total de MAL cuando los metadatos de AniList fueron validados
            // para esta misma ficha (mismo malId); así la numeración es comprobable.
            mal_episode_count: bundle
                .meta
                .as_ref()
                .filter(|m| detail.mal_id.is_some() && m.mal_id == detail.mal_id)
                .and_then(|m| m.episodes)
                .filter(|n| *n > 0),
        })
    }

    /// Muestra u actualiza el OSD de volumen (único, sin revelar los controles).
    pub fn osd_volume(&mut self, value: f32, muted: bool, now: f64) {
        let reduced = self.cfg.reduced_motion;
        if let Some(p) = self.player.as_mut() {
            update_volume_osd(
                &mut p.osd,
                &mut p.last_volume_level,
                value,
                muted,
                now,
                reduced,
            );
        }
    }

    /// Muestra un aviso breve con icono (no reinicia la actividad de los controles).
    pub fn osd_hint(&mut self, icon: Option<&'static str>, text: impl Into<String>, now: f64) {
        if let Some(p) = self.player.as_mut() {
            p.osd = Some(PlayerOsd::Hint {
                icon,
                text: text.into(),
                started: now,
            });
        }
    }

    pub fn start_episode_with(
        &mut self,
        bundle: DetailBundle,
        episode: i32,
        progress: Option<EpisodeProgressRow>,
    ) {
        let Some(ctx) = Self::episode_context_from_bundle(&bundle, episode, progress) else {
            self.toast("Ese episodio no está disponible.", ToastKind::Error);
            return;
        };
        let numbers: Vec<i32> = bundle
            .detail
            .sorted_episodes()
            .iter()
            .map(|e| e.number)
            .collect();
        // El estado de detalle debe corresponder al anime en reproducción (para volver atrás).
        let need_install = self
            .detail
            .as_ref()
            .and_then(|d| d.bundle.as_ref())
            .map(|b| b.detail.id != bundle.detail.id)
            .unwrap_or(true);
        if need_install {
            let slug = bundle.detail.slug.clone();
            self.install_detail_bundle(&slug, bundle);
        }
        self.open_session(ctx, numbers);
    }

    fn open_session(&mut self, ctx: EpisodeContext, episode_numbers: Vec<i32>) {
        let Some(engine) = self.engine.clone() else {
            let msg = self
                .engine_error
                .clone()
                .unwrap_or_else(|| "No se pudo iniciar el reproductor de vídeo.".into());
            self.toast(msg, ToastKind::Error);
            return;
        };
        // Cancelar la consulta de AniSkip de la sesión anterior (solicitud obsoleta).
        if let Some(handle) = self.skip_task.take() {
            handle.abort();
        }
        // Si había una sesión activa, guardar su progreso antes de reemplazarla.
        if let Some(prev) = &mut self.player {
            let watched = prev.session.is_watched().then_some(true);
            let up = prev.session.progress_update(watched);
            let _ = self.db.save_progress(&up);
            prev.session.stop();
        }
        self.session_counter += 1;
        let sid = self.session_counter;
        let now_ui = self.ctx.input(|i| i.time);
        let (slug, episode) = (ctx.slug.clone(), ctx.episode);
        // ¿Los embeds de este episodio ya se precargaron durante la cuenta atrás?
        let pre = self
            .preload
            .ready
            .take()
            .filter(|p| p.slug == slug && p.episode == episode && !p.embeds.is_empty());
        self.preload.attempted = None;
        let mut session = PlayerSession::new(engine, sid, ctx, &self.cfg);
        let mut pre_action: Option<AttemptAction> = None;
        if let Some(p) = &pre {
            session.set_candidates(p.embeds.clone());
            pre_action = Some(session.next_attempt());
        }
        self.player = Some(PlayerUiState::new(session, episode_numbers, now_ui));
        self.external_play_pending = None;
        if let Some(action) = pre_action {
            self.handle_attempt(sid, action);
        } else {
            self.spawn_sources(sid, slug, episode, 0);
        }
        self.ctx.request_repaint();
    }

    /// Lanza en segundo plano la consulta de AniSkip del episodio actual con caché SQLite.
    /// Nunca bloquea la reproducción; una nueva consulta cancela la anterior.
    pub fn spawn_skip_fetch(&mut self, req: crate::player::playback::SkipFetchRequest) {
        if let Some(handle) = self.skip_task.take() {
            handle.abort();
        }
        let providers = self.providers.clone();
        let db = self.db.clone();
        let bus = self.bus.clone();
        self.skip_task = Some(self.rt.spawn(async move {
            let result = crate::services::skip::load_skip_times(
                &providers,
                &db,
                req.mal_id,
                req.episode,
                req.episode_length,
                req.mal_episode_count,
            )
            .await;
            bus.send(AppEvent::SkipTimes {
                session_id: req.session_id,
                result,
            });
        }));
    }

    /// Prepara (sin descargar vídeo) los embeds del siguiente episodio durante los últimos
    /// 15 s, para reducir la espera al pasar de episodio.
    fn maybe_preload_next(&mut self) {
        if !self.cfg.autoplay_next {
            return;
        }
        let Some(p) = &self.player else {
            return;
        };
        if p.session.autoplay_remaining().is_none() {
            return;
        }
        let current = p.session.ctx.episode;
        let Some(next) = p.episode_numbers.iter().find(|n| **n > current).copied() else {
            return;
        };
        let slug = p.session.ctx.slug.clone();
        if self
            .preload
            .ready
            .as_ref()
            .map(|r| r.slug == slug && r.episode == next)
            .unwrap_or(false)
        {
            return;
        }
        let key = (slug.clone(), next);
        if self.preload.attempted.as_ref() == Some(&key) {
            return;
        }
        self.preload.attempted = Some(key);
        let providers = self.providers.clone();
        let bus = self.bus.clone();
        let prefer_dub = self.cfg.prefer_dub;
        let preferred = self.cfg.preferred_server.clone();
        let slug_task = slug.clone();
        self.rt.spawn(async move {
            let result: Result<Vec<crate::models::Embed>, String> =
                match providers.episodes.episode_sources(&slug_task, next).await {
                    Ok(src) => {
                        let embeds = rank_embeds(&src.embeds, prefer_dub, &preferred);
                        if embeds.is_empty() {
                            Err("sin servidores compatibles".into())
                        } else {
                            Ok(embeds)
                        }
                    }
                    Err(e) => Err(e.to_string()),
                };
            bus.send(AppEvent::NextSources {
                slug: slug_task,
                episode: next,
                result,
            });
        });
    }

    pub fn spawn_sources(&self, session_id: u64, slug: String, episode: i32, attempt: u64) {
        let providers = self.providers.clone();
        let bus = self.bus.clone();
        let db = self.db.clone();
        let audio_language = self.cfg.audio_language.clone();
        let accept_other_audio = self.cfg.accept_other_audio;
        let preferred_quality = self.cfg.preferred_quality.clone();
        let preferred_server = self.cfg.preferred_server.clone();
        let prefer_dub_legacy = self.cfg.prefer_dub;
        self.rt.spawn(async move {
            let external = crate::providers::stremio::is_external_slug(&slug);
            // Fuentes nativas de AnimeAV1 (solo si la ficha es nativa).
            let (native_result, native_embeds, native_raw_names) = if external {
                (None, Vec::new(), Vec::new())
            } else {
                match providers.episodes.episode_sources(&slug, episode).await {
                    Ok(src) => {
                        let names: Vec<String> = {
                            let mut v: Vec<String> = src
                                .embeds
                                .iter()
                                .map(|e| e.name.clone())
                                .collect::<std::collections::BTreeSet<_>>()
                                .into_iter()
                                .collect();
                            v.truncate(6);
                            v
                        };
                        (Some(Ok(())), src.embeds, names)
                    }
                    Err(e) => (Some(Err(e.to_string())), Vec::new(), Vec::new()),
                }
            };
            // Fuentes directas del addon (proveedor base + proveedores asociados a la ficha).
            let addon_embeds = crate::services::aggregator::episode_embeds(
                &providers.stremio,
                &db,
                &slug,
                episode,
            )
            .await;
            let mut raw = native_embeds;
            raw.extend(addon_embeds);
            let prefs = RankPrefs {
                audio_language: &audio_language,
                accept_other_audio,
                preferred_quality: &preferred_quality,
                preferred_server: &preferred_server,
                prefer_dub_legacy,
            };
            let stats = db.server_stats_map();
            let ranked = rank_candidates(&raw, &prefs, &stats, crate::database::now_unix());
            let result: Result<Vec<crate::models::Embed>, String> = if !ranked.is_empty() {
                Ok(ranked)
            } else if let Some(Err(e)) = native_result {
                Err(e)
            } else if !native_raw_names.is_empty() {
                Err(format!(
                    "el proveedor solo ofrece servidores no compatibles ({})",
                    native_raw_names.join(", ")
                ))
            } else if !raw.is_empty() {
                Err("No hay fuentes compatibles con el idioma elegido.".to_string())
            } else {
                Err("No hay fuentes disponibles para este episodio.".to_string())
            };
            bus.send(AppEvent::SourcesLoaded {
                session_id,
                attempt,
                result,
            });
        });
    }

    pub fn spawn_resolve(&self, session_id: u64, attempt: u64, embed: crate::models::Embed) {
        let providers = self.providers.clone();
        let bus = self.bus.clone();
        self.rt.spawn(async move {
            let result = providers
                .streams
                .resolve(&embed)
                .await
                .map_err(|e| e.to_string());
            bus.send(AppEvent::StreamResolved {
                session_id,
                attempt,
                embed,
                result,
            });
        });
    }

    pub fn handle_attempt(&mut self, session_id: u64, action: AttemptAction) {
        match action {
            AttemptAction::Resolve { attempt, embed } => {
                let (provider, server) = provider_server_key(&embed);
                self.db.record_server_attempt(&provider, &server);
                self.spawn_resolve(session_id, attempt, embed);
            }
            AttemptAction::RefreshSources { attempt } => {
                if let Some(p) = &self.player {
                    if p.session.session_id == session_id {
                        let (slug, ep) = (p.session.ctx.slug.clone(), p.session.ctx.episode);
                        self.spawn_sources(session_id, slug, ep, attempt);
                    }
                }
            }
            AttemptAction::Failed => {}
        }
    }

    /// Guarda progreso en SQLite y actualiza el estado de "Mi lista" y la ficha.
    pub fn persist_progress(&mut self, up: ProgressUpdate) {
        if let Err(e) = self.db.save_progress(&up) {
            tracing::error!("no se pudo guardar el progreso: {e}");
        }
        if let Some(p) = &mut self.player {
            p.session.mark_saved(Instant::now());
        }
        if let Some(d) = &mut self.detail {
            if d.bundle.as_ref().map(|b| b.detail.id) == Some(up.anime_id) {
                d.refresh_db(&self.db);
            }
        }
        self.mylist.dirty = true;
    }

    fn save_current_player_progress(&mut self) {
        let update = if let Some(p) = &self.player {
            let watched = p.session.is_watched().then_some(true);
            Some(p.session.progress_update(watched))
        } else {
            None
        };
        if let Some(up) = update {
            self.persist_progress(up);
        }
    }

    pub fn exit_player(&mut self) {
        self.save_current_player_progress();
        if let Some(handle) = self.skip_task.take() {
            handle.abort();
        }
        if let Some(p) = &mut self.player {
            p.session.stop();
        }
        self.player = None;
        self.preload = PreloadState::default();
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        if let Some(d) = &mut self.detail {
            d.refresh_db(&self.db);
        }
        self.mylist.dirty = true;
        self.ctx.request_repaint();
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    pub fn toggle_fullscreen(&mut self) {
        self.set_fullscreen(!self.fullscreen);
    }

    /// Salta al episodio anterior/siguiente disponible dentro del anime en reproducción.
    pub fn play_relative_episode(&mut self, delta: i32) {
        let Some(player) = &self.player else {
            return;
        };
        let current = player.session.ctx.episode;
        let target = player
            .episode_numbers
            .iter()
            .position(|n| *n == current)
            .and_then(|idx| {
                let next_idx = idx as i32 + delta;
                if next_idx < 0 {
                    None
                } else {
                    player.episode_numbers.get(next_idx as usize).copied()
                }
            });
        let Some(target) = target else {
            return;
        };
        self.switch_episode_in_player(target);
    }

    pub fn switch_episode_in_player(&mut self, episode: i32) {
        let Some(detail) = &self.detail else {
            return;
        };
        let Some(bundle) = detail.bundle.as_ref().map(|b| (**b).clone()) else {
            return;
        };
        let progress = self.db.episode_progress(bundle.detail.id, episode);
        let Some(ctx) = Self::episode_context_from_bundle(&bundle, episode, progress) else {
            return;
        };
        let numbers: Vec<i32> = bundle
            .detail
            .sorted_episodes()
            .iter()
            .map(|e| e.number)
            .collect();
        self.open_session(ctx, numbers);
    }

    fn on_episode_ended(&mut self) {
        if !self.cfg.autoplay_next {
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        // Si el usuario canceló la reproducción automática en este episodio, se respeta.
        if player.session.autoplay_cancelled {
            return;
        }
        let current = player.session.ctx.episode;
        let next = player
            .episode_numbers
            .iter()
            .find(|n| **n > current)
            .copied();
        if let Some(next) = next {
            self.switch_episode_in_player(next);
        }
    }

    pub fn retry_playback(&mut self) {
        if let Some(p) = &mut self.player {
            let attempt = p.session.prepare_retry();
            let sid = p.session.session_id;
            let (slug, ep) = (p.session.ctx.slug.clone(), p.session.ctx.episode);
            p.last_activity = self.last_frame_time;
            self.spawn_sources(sid, slug, ep, attempt);
        }
    }

    /// Abre un episodio desde fuera de la ficha (Continuar viendo / Últimos episodios):
    /// obtiene la ficha en segundo plano y la reproduce dejándola como origen del reproductor.
    pub fn play_external(&mut self, slug_in: &str, episode: i32) {
        if self.external_play_pending.is_some() {
            return;
        }
        let slug = slug_in.to_string();
        let ep = episode;
        self.external_play_pending = Some((slug.clone(), ep));
        let providers = self.providers.clone();
        let db = self.db.clone();
        let bus = self.bus.clone();
        self.rt.spawn(async move {
            let result: Result<DetailBundle, String> =
                if crate::providers::stremio::is_external_slug(&slug) {
                    crate::services::aggregator::provider_detail(&providers, &db, &slug).await
                } else {
                    async {
                        let detail = providers
                            .episodes
                            .detail(&slug)
                            .await
                            .map_err(|e| e.to_string())?;
                        let meta = providers
                            .metadata
                            .metadata_for(&detail)
                            .await
                            .ok()
                            .flatten();
                        Ok(DetailBundle { detail, meta })
                    }
                    .await
                };
            bus.send(AppEvent::ExternalPlay {
                slug,
                episode: ep,
                result,
            });
        });
    }

    // -------------------------------------------------------- Mi lista

    pub fn refresh_mylist(&mut self) {
        self.mylist.favorites = self.db.favorites();
        let states = self.db.anime_states();
        self.mylist.in_progress = states
            .iter()
            .filter(|s| !s.completed && s.last_episode.is_some())
            .cloned()
            .collect();
        self.mylist.finished = states.into_iter().filter(|s| s.completed).collect();
        self.mylist.continue_items = self.db.continue_watching();
        self.mylist.dirty = false;
    }

    // -------------------------------------------------------- eventos

    fn handle_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::Home { result } => match result {
                Ok(data) => {
                    if let Ok(json) = serde_json::to_string(&data) {
                        let _ = self
                            .db
                            .cache_put(CacheTable::Catalog, HOME_CACHE_KEY, &json);
                    }
                    if let Some(hero) = &data.hero {
                        if let Some(mal_id) = hero.detail.mal_id {
                            let _ = self.db.link_put(
                                mal_id,
                                &hero.detail.slug,
                                Some(hero.detail.id),
                                &hero.detail.title,
                            );
                        }
                    }
                    self.home.data = Some(Arc::new(data));
                    self.home.loading = false;
                    self.home.error = None;
                }
                Err(e) => {
                    self.home.loading = false;
                    if self.home.data.is_none() {
                        self.home.error = Some(e);
                    } else {
                        self.toast(
                            "No se pudo actualizar el catálogo. Se muestran los últimos datos guardados.",
                            ToastKind::Error,
                        );
                    }
                }
            },
            AppEvent::Catalog {
                request_id,
                page,
                append,
                result,
            } => {
                if request_id != self.explore.request_id {
                    return; // respuesta obsoleta
                }
                if append {
                    self.explore.loading_more = false;
                    match result {
                        Ok(outcome) => {
                            for item in &outcome.page.media {
                                let key =
                                    crate::providers::stremio::catalog_dedupe_key(&item.title);
                                let duplicate = self.explore.items.iter().any(|i| {
                                    i.slug == item.slug
                                        || (!key.is_empty()
                                            && crate::providers::stremio::catalog_dedupe_key(
                                                &i.title,
                                            ) == key)
                                });
                                if !duplicate {
                                    self.explore.items.push(item.clone());
                                }
                            }
                            let p = &outcome.page;
                            self.explore.loaded_page = p.current_page.max(page);
                            self.explore.total_pages = p.total_pages;
                            self.explore.total_results = p.total_results;
                            self.explore.has_next = p.has_next_page;
                            self.explore.load_more_error = None;
                        }
                        Err(e) => {
                            self.explore.load_more_error = Some(e);
                        }
                    }
                } else {
                    self.explore.loading = false;
                    match result {
                        Ok(outcome) => {
                            for link in &outcome.links {
                                let _ = self.db.link_put(
                                    link.mal_id,
                                    &link.slug,
                                    link.anime_id,
                                    &link.title,
                                );
                            }
                            let p = &outcome.page;
                            self.explore.items = p.media.clone();
                            self.explore.loaded_page = p.current_page.max(1);
                            self.explore.total_pages = p.total_pages;
                            self.explore.total_results = p.total_results;
                            self.explore.has_next = p.has_next_page;
                            self.explore.error = None;
                        }
                        Err(e) => {
                            self.explore.items.clear();
                            self.explore.error = Some(e);
                            self.explore.has_next = false;
                        }
                    }
                }
            }
            AppEvent::Detail {
                request_id,
                slug,
                result,
            } => {
                let matches = self
                    .detail
                    .as_ref()
                    .map(|d| d.slug == slug && d.request_id == request_id)
                    .unwrap_or(false);
                if !matches {
                    return;
                }
                match result {
                    Ok(bundle) => {
                        if let Ok(json) = serde_json::to_string(&bundle) {
                            let _ = self.db.cache_put(
                                CacheTable::Metadata,
                                &format!("detail:{slug}"),
                                &json,
                            );
                        }
                        if let Some(mal_id) = bundle.detail.mal_id {
                            let _ = self.db.link_put(
                                mal_id,
                                &bundle.detail.slug,
                                Some(bundle.detail.id),
                                &bundle.detail.title,
                            );
                        }
                        if let Some(d) = &mut self.detail {
                            d.set_bundle(bundle);
                            d.loading = false;
                            d.refresh_db(&self.db);
                        }
                    }
                    Err(e) => {
                        if let Some(d) = &mut self.detail {
                            d.loading = false;
                            if d.bundle.is_some() {
                                self.toast(
                                    format!("No se pudo actualizar la ficha: {e}"),
                                    ToastKind::Error,
                                );
                            } else {
                                d.error = Some(e);
                            }
                        }
                    }
                }
            }
            AppEvent::ExternalPlay {
                slug,
                episode,
                result,
            } => {
                self.external_play_pending = None;
                match result {
                    Ok(bundle) => {
                        if let Ok(json) = serde_json::to_string(&bundle) {
                            let _ = self.db.cache_put(
                                CacheTable::Metadata,
                                &format!("detail:{slug}"),
                                &json,
                            );
                        }
                        // Deja la ficha como origen del reproductor (volver → ficha).
                        self.install_detail_bundle(&slug, bundle.clone());
                        let progress = self.db.episode_progress(bundle.detail.id, episode);
                        self.start_episode_with(bundle, episode, progress);
                    }
                    Err(e) => {
                        self.toast(
                            format!("No se pudo abrir el episodio: {e}"),
                            ToastKind::Error,
                        );
                    }
                }
            }
            AppEvent::SourcesLoaded {
                session_id,
                attempt,
                result,
            } => {
                let action = match &mut self.player {
                    Some(p) if p.session.session_id == session_id => {
                        p.session.on_sources_loaded(attempt, result)
                    }
                    _ => None,
                };
                if let Some(a) = action {
                    self.handle_attempt(session_id, a);
                }
            }
            AppEvent::StreamResolved {
                session_id,
                attempt,
                embed,
                result,
            } => {
                let (provider, server) = provider_server_key(&embed);
                let resolved_ok = result.is_ok();
                let action = match &mut self.player {
                    Some(p) if p.session.session_id == session_id => {
                        p.session.on_stream_resolved(attempt, &embed, result)
                    }
                    _ => None,
                };
                if !resolved_ok {
                    self.db.record_server_error(&provider, &server);
                }
                if let Some(a) = action {
                    self.handle_attempt(session_id, a);
                }
            }
            AppEvent::SkipTimes { session_id, result } => {
                if let Some(p) = self.player.as_mut() {
                    if p.session.session_id == session_id {
                        match result {
                            Ok(intervals) => p.session.set_skip_result(intervals),
                            Err(e) => {
                                // AniSkip es opcional: si falla, no se muestran errores molestos.
                                tracing::debug!(
                                    "AniSkip sin datos para la sesión {session_id}: {e}"
                                );
                            }
                        }
                    }
                }
            }
            AppEvent::NextSources {
                slug,
                episode,
                result,
            } => {
                let still_relevant = self
                    .player
                    .as_ref()
                    .map(|p| p.session.ctx.slug == slug)
                    .unwrap_or(false);
                if still_relevant {
                    if let Ok(embeds) = result {
                        if !embeds.is_empty() {
                            self.preload.ready = Some(PreloadedSources {
                                slug,
                                episode,
                                embeds,
                            });
                        }
                    }
                }
            }
            AppEvent::Image { url, result } => {
                let ctx = self.ctx.clone();
                self.images.on_loaded(&ctx, &url, result);
            }
            AppEvent::UpdateChecked { manual, result } => match result {
                Ok(Some(info)) => {
                    let version = info.version.to_string();
                    self.update.status = UpdateStatus::Available(info);
                    if !manual {
                        self.toast(
                            format!(
                                "Nueva versión {version} disponible · Ajustes › Actualizaciones"
                            ),
                            ToastKind::Info,
                        );
                    }
                }
                Ok(None) => {
                    // El estado «Al día» se refleja en la propia sección de Ajustes; no hace
                    // falta un aviso emergente adicional.
                    self.update.status = UpdateStatus::UpToDate;
                }
                Err(e) => {
                    if manual {
                        self.update.status = UpdateStatus::Error(e);
                    } else {
                        // Comprobación silenciosa fallida (sin red, etc.): no molestar.
                        self.update.status = UpdateStatus::Idle;
                    }
                }
            },
            AppEvent::UpdateProgress { done, total } => {
                if matches!(self.update.status, UpdateStatus::Downloading { .. }) {
                    self.update.status = UpdateStatus::Downloading { done, total };
                }
            }
            AppEvent::UpdateReady { result } => match result {
                Ok(path) => {
                    self.update.status = UpdateStatus::Installing;
                    // Guardar progreso y preferencias antes de ceder el control al instalador.
                    if let Some(p) = &self.player {
                        let up = p.session.progress_update(None);
                        self.persist_progress(up);
                    }
                    let _ = self.db.save_config(&self.cfg);
                    match crate::services::update::launch_installer(&path) {
                        Ok(()) => {
                            tracing::info!(
                                "actualización: instalador lanzado ({})",
                                path.display()
                            );
                            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => {
                            tracing::error!("no se pudo iniciar el instalador: {e}");
                            self.update.status = UpdateStatus::Error(
                                "No se pudo iniciar el instalador. Inténtalo de nuevo.".into(),
                            );
                        }
                    }
                }
                Err(e) => self.update.status = UpdateStatus::Error(e),
            },
        }
    }

    // ---------------------------------------------------- ciclo de frame

    /// Lógica previa al dibujado (sin pintar nada).
    pub fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now_ui = ctx.input(|i| i.time);
        self.last_frame_time = now_ui;
        crate::ui::set_reduced_motion(ctx, self.cfg.reduced_motion);
        self.images.begin_frame();

        // 1) Eventos de red / imágenes.
        while let Ok(ev) = self.events.try_recv() {
            self.handle_event(ev);
        }

        // 1 bis) Actualizaciones: comprobación silenciosa una vez por sesión (no bloquea).
        if !self.update.auto_checked && now_ui > 4.0 {
            self.update.auto_checked = true;
            self.check_updates(false);
        }

        // 2) Reproductor: eventos de mpv + estado de la sesión.
        if self.player.is_some() {
            let mpv_events = self
                .engine
                .as_ref()
                .and_then(|e| e.mpv())
                .map(|m| m.drain_events())
                .unwrap_or_default();
            for ev in &mpv_events {
                if let crate::player::mpv::MpvEventKind::Log {
                    prefix,
                    level,
                    text,
                } = ev
                {
                    tracing::debug!(target: "mpv", "[{level}] {prefix}: {text}");
                }
            }
            let now = Instant::now();
            let mut signals = SessionSignals::default();
            let mut update: Option<ProgressUpdate> = None;
            let mut action: Option<(u64, AttemptAction)> = None;
            let mut config_sync: Option<PlayerConfigSnapshot> = None;
            let mut skip_fetch: Option<crate::player::playback::SkipFetchRequest> = None;
            let mut stat_success: Option<(String, String, Option<u64>, Option<String>)> = None;
            let mut stat_interruption: Option<(String, String, u64)> = None;
            if let Some(p) = self.player.as_mut() {
                signals = p.session.update(now, &mpv_events, &self.cfg);
                // Estadísticas locales: intento de carga → primer fotograma, buffering.
                if p.session.current_stream.is_some()
                    && p.session.state == PlaybackState::Loading
                    && p.video_load_started.is_none()
                {
                    p.video_load_started = Some(now);
                }
                if p.session.buffering && p.buffering_started.is_none() {
                    p.buffering_started = Some(now);
                }
                if !p.session.buffering {
                    if let Some(started) = p.buffering_started.take() {
                        let ms = now.duration_since(started).as_millis() as u64;
                        if ms > 800 && p.session.has_video {
                            if let Some(embed) = &p.session.current_embed {
                                let (pr, sv) = provider_server_key(embed);
                                stat_interruption = Some((pr, sv, ms));
                            }
                        }
                    }
                }
                if p.session.has_video && !p.video_stats_recorded {
                    p.video_stats_recorded = true;
                    if let Some(embed) = &p.session.current_embed {
                        let (pr, sv) = provider_server_key(embed);
                        let startup = p
                            .video_load_started
                            .take()
                            .map(|st| now.duration_since(st).as_millis() as u64);
                        let res = (p.session.video_height > 0)
                            .then(|| format!("{}p", p.session.video_height));
                        stat_success = Some((pr, sv, startup, res));
                    }
                }
                if p.session.current_stream.is_none() && !p.session.has_video {
                    p.video_load_started = None;
                    p.video_stats_recorded = false;
                }
                if signals.save_progress || signals.episode_ended {
                    let watched = if signals.episode_ended || p.session.is_watched() {
                        Some(true)
                    } else {
                        None
                    };
                    update = Some(p.session.progress_update(watched));
                }
                // Sincroniza preferencias de reproducción con la configuración persistida.
                let (vol, muted, speed, subs, aid, sid) = (
                    p.session.volume,
                    p.session.muted,
                    p.session.speed,
                    p.session.subtitles_enabled,
                    p.session.audio_pref,
                    p.session.subtitle_pref,
                );
                if (self.cfg.volume - vol).abs() > 0.001
                    || self.cfg.muted != muted
                    || (self.cfg.speed - speed).abs() > 0.001
                    || self.cfg.subtitles_enabled != subs
                    || self.cfg.audio_track != aid
                    || self.cfg.subtitle_track != sid
                {
                    config_sync = Some((vol, muted, speed, subs, aid, sid));
                }
                if let Some(a) = p.session.take_attempt() {
                    action = Some((p.session.session_id, a));
                }
                if let Some(req) = p.session.take_skip_fetch() {
                    skip_fetch = Some(req);
                }
                // Mientras se busca/carga o hasta que mpv entrega el primer fotograma, se
                // sondea el estado periódicamente (sin bucles a máxima frecuencia).
                let awaiting_video = !p.session.has_video && p.session.current_stream.is_some();
                if matches!(
                    p.session.state,
                    PlaybackState::Loading | PlaybackState::Resolving
                ) || awaiting_video
                    || p.session.buffering
                {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            if let Some((provider, server, startup, resolution)) = stat_success {
                self.db.record_server_success(
                    &provider,
                    &server,
                    startup,
                    None,
                    resolution.as_deref(),
                );
            }
            if let Some((provider, server, ms)) = stat_interruption {
                self.db
                    .record_server_interruption(&provider, &server, Some(ms));
            }
            if let Some(up) = update {
                self.persist_progress(up);
            }
            if let Some((vol, muted, speed, subs, aid, sid)) = config_sync {
                self.cfg.volume = vol;
                self.cfg.muted = muted;
                self.cfg.speed = speed;
                self.cfg.subtitles_enabled = subs;
                self.cfg.audio_track = aid;
                self.cfg.subtitle_track = sid;
                let _ = self.db.save_config(&self.cfg);
            }
            if let Some(req) = skip_fetch {
                self.spawn_skip_fetch(req);
            }
            if let Some(kind) = signals.auto_skipped {
                self.osd_hint(
                    Some(crate::ui::icons::SKIP_FORWARD),
                    kind.skipped_label().to_string(),
                    now_ui,
                );
            }
            if let Some((sid, a)) = action {
                self.handle_attempt(sid, a);
            }
            if signals.episode_ended {
                self.on_episode_ended();
            }
            // Precarga de los embeds del siguiente episodio en los últimos 15 s.
            if self.player.is_some() {
                self.maybe_preload_next();
            }
        }

        // 3) Búsqueda/exploración con debounce.
        if self.route == Route::Explore && self.explore.pending {
            if now_ui - self.explore.pending_since >= 0.28 {
                self.spawn_explore(true);
            } else {
                let remaining = 0.28 - (now_ui - self.explore.pending_since);
                ctx.request_repaint_after(Duration::from_secs_f64(remaining.max(0.01)));
            }
        }

        // 4) Mi lista perezosa.
        if self.route == Route::MyList && self.mylist.dirty {
            self.refresh_mylist();
        }

        // 5) Toast: caducidad.
        if let Some(t) = &self.toast {
            let age = now_ui - t.started;
            if age > 3.8 {
                self.toast = None;
            } else if age > 3.0 {
                ctx.request_repaint();
            }
        }

        // 6) Atajos globales de catálogo.
        let modal_open = self.settings_open;
        if !modal_open && self.player.is_none() {
            let typing = ctx.memory(|m| m.focused()).is_some();
            if !typing {
                let ctrl_f = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F));
                let slash = ctx.input(|i| i.key_pressed(egui::Key::Slash));
                if ctrl_f || slash {
                    self.focus_explore_search();
                }
            }
        }
        if modal_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.settings_open = false;
        }

        // 7) Captura de pantalla (F12) para auditoría visual.
        if ctx.input(|i| i.key_pressed(egui::Key::F12)) {
            self.screenshot_counter += 1;
            let dir = self.paths.data_dir.join("screenshots");
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("captura-{:03}.png", self.screenshot_counter));
            let path_log = path.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.resolution();
                let mut buf: Vec<u8> = Vec::with_capacity(w * h * 4);
                for p in img.pixels() {
                    let [r, g, b, a] = p.to_srgba_unmultiplied();
                    buf.extend_from_slice(&[r, g, b, a]);
                }
                match image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8) {
                    Ok(()) => tracing::info!("captura guardada en {}", path_log.display()),
                    Err(e) => tracing::warn!("no se pudo guardar la captura: {e}"),
                }
            });
        }

        // 8) Mantenimiento de la caché de texturas.
        self.images.end_frame();
    }

    /// Dibuja la interfaz de la aplicación.
    pub fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.player.is_some() {
            self.view_player(ui);
            return;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(crate::ui::theme::BG))
            .show(ui, |ui| {
                self.view_shell(ui);
            });
    }

    pub fn on_exit(&mut self, _gl: Option<&glow::Context>) {
        if let Some(handle) = self.skip_task.take() {
            handle.abort();
        }
        if self.player.is_some() {
            self.save_current_player_progress();
        }
        // Recordar tamaño de ventana y preferencias.
        let vp = self.ctx.input(|i| i.viewport().clone());
        if let Some(rect) = vp.inner_rect {
            let size = rect.size();
            if size.x >= 400.0 && size.y >= 300.0 {
                self.cfg.window_width = size.x;
                self.cfg.window_height = size.y;
            }
        }
        let _ = self.db.save_config(&self.cfg);
        if let Some(p) = &mut self.player {
            p.session.stop();
        }
        self.player = None;
        self.engine = None;
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        App::logic(self, ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        App::ui(self, ui, frame);
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        App::on_exit(self, gl);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}
