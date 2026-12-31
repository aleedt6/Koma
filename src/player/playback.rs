//! Sesión de reproducción: estado del episodio, servidores, pistas, progreso y fallback.

use crate::core::config::{Config, SkipMode};
use crate::models::{validate_skip_intervals, Embed, ResolvedStream, SkipInterval, SkipKind};
use crate::player::mpv::{Mpv, MpvEventKind, MPV_END_FILE_REASON_EOF, MPV_END_FILE_REASON_ERROR};
use crate::player::renderer::PlayerEngine;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
const PROGRESS_SAVE_INTERVAL: Duration = Duration::from_secs(5);
const WATCHED_RATIO: f64 = 0.9;

#[derive(Debug, Clone, PartialEq)]
pub enum PlaybackState {
    Resolving,
    Loading,
    Playing,
    Paused,
    Ended,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackInfo {
    pub id: i64,
    pub kind: TrackKind,
    pub label: String,
    pub lang: String,
    pub selected: bool,
    pub default: bool,
}

/// Datos del episodio que se está reproduciendo (para guardar progreso y cabecera).
#[derive(Debug, Clone)]
pub struct EpisodeContext {
    pub anime_id: i64,
    pub slug: String,
    pub title: String,
    pub cover: String,
    pub kind: String,
    pub year: Option<i32>,
    pub episode: i32,
    pub episode_title: Option<String>,
    pub episode_count: i32,
    pub thumbnail: String,
    /// Posición guardada en SQLite para reanudar (0 si no hay).
    pub resume_position: f64,
    /// Duración guardada previamente (0 si se desconoce).
    pub saved_duration: f64,
    /// Identificador de MyAnimeList de esta entrada (para AniSkip).
    pub mal_id: Option<i64>,
    /// Total de episodios según los metadatos validados de AniList/MAL (si se conoce).
    pub mal_episode_count: Option<i32>,
}

/// Petición de tiempos de salto para el episodio en curso (la ejecuta la capa superior).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkipFetchRequest {
    pub session_id: u64,
    pub mal_id: i64,
    pub episode: i32,
    pub episode_length: f64,
    pub mal_episode_count: Option<i32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct SkipIntervalState {
    /// El intervalo ya se saltó (automática o manualmente): no se vuelve a saltar solo.
    skipped: bool,
    /// Se saltó automáticamente (habilita la supresión si el usuario retrocede).
    auto_skipped: bool,
    /// El usuario retrocedió manualmente tras un salto automático: no volver a saltar solo.
    suppressed: bool,
}

/// Modo configurado para un tipo de contenido saltable.
pub fn skip_mode_for(kind: SkipKind, cfg: &Config) -> SkipMode {
    match kind {
        SkipKind::Opening => cfg.skip_openings,
        SkipKind::Ending => cfg.skip_endings,
        SkipKind::Recap => cfg.skip_recaps,
    }
}

/// Qué debe hacer la capa superior tras un intento fallido.
#[derive(Debug, Clone)]
pub enum AttemptAction {
    /// Resolver este embed con el proveedor de streams.
    Resolve { attempt: u64, embed: Embed },
    /// Volver a pedir los embeds del episodio a la API (enlaces caducados).
    RefreshSources { attempt: u64 },
    /// No quedan servidores: estado de error.
    Failed,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionSignals {
    /// Hay que guardar el progreso en SQLite.
    pub save_progress: bool,
    /// El episodio terminó (EOF real).
    pub episode_ended: bool,
    /// Cambió alguna preferencia (volumen, pistas, velocidad...).
    pub config_changed: bool,
    /// La UI debe pedir repintado (cambio de estado).
    pub state_changed: bool,
    /// Un intervalo se saltó automáticamente (para el aviso breve en pantalla).
    pub auto_skipped: Option<SkipKind>,
}

pub struct PlayerSession {
    engine: Arc<PlayerEngine>,
    pub session_id: u64,
    pub ctx: EpisodeContext,
    pub state: PlaybackState,
    pending: VecDeque<Embed>,
    tried: HashSet<String>,
    failed: Vec<String>,
    /// Todos los embeds compatibles conocidos del episodio (para el selector de servidor).
    pub all_candidates: Vec<Embed>,
    sources_refreshed: bool,
    attempt: u64,
    pub current_embed: Option<Embed>,
    pub current_stream: Option<ResolvedStream>,
    load_started: Option<Instant>,
    started_once: bool,

    /// Posición a la que se debe saltar al cargar el siguiente stream.
    pending_resume: Option<f64>,
    /// Última posición conocida (para conservar posición al cambiar de servidor).
    last_known_pos: f64,

    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub buffering: bool,
    pub has_video: bool,
    pub video_aspect: f32,
    pub video_width: i64,
    pub video_height: i64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub subtitles_enabled: bool,
    pub audio_tracks: Vec<TrackInfo>,
    pub subtitle_tracks: Vec<TrackInfo>,
    pub audio_pref: Option<i64>,
    pub subtitle_pref: Option<i64>,
    hwdec_applied: bool,
    /// Acción pendiente generada por un fallo de reproducción (la ejecuta la capa superior).
    pending_action: Option<AttemptAction>,

    // ---- AniSkip ----
    pub skip_intervals: Vec<SkipInterval>,
    skip_states: Vec<SkipIntervalState>,
    skip_prev_pos: f64,
    skip_fetch_started: bool,
    pending_skip_fetch: Option<SkipFetchRequest>,
    /// El usuario canceló la reproducción automática para este episodio.
    pub autoplay_cancelled: bool,

    last_save: Instant,
    last_saved_position: f64,
}

impl PlayerSession {
    pub fn new(
        engine: Arc<PlayerEngine>,
        session_id: u64,
        ctx: EpisodeContext,
        cfg: &Config,
    ) -> Self {
        let can_resume = ctx.resume_position > cfg.resume_threshold_secs
            && (ctx.saved_duration <= 0.0
                || ctx.resume_position < ctx.saved_duration * WATCHED_RATIO);
        let pending_resume = can_resume.then_some(ctx.resume_position);
        let s = Self {
            engine,
            session_id,
            ctx,
            state: PlaybackState::Resolving,
            pending: VecDeque::new(),
            tried: HashSet::new(),
            failed: Vec::new(),
            all_candidates: Vec::new(),
            sources_refreshed: false,
            attempt: 0,
            current_embed: None,
            current_stream: None,
            load_started: None,
            started_once: false,
            pending_resume,
            last_known_pos: 0.0,
            position: 0.0,
            duration: 0.0,
            paused: false,
            buffering: false,
            has_video: false,
            video_aspect: 16.0 / 9.0,
            video_width: 0,
            video_height: 0,
            volume: cfg.volume,
            muted: cfg.muted,
            speed: cfg.speed,
            subtitles_enabled: cfg.subtitles_enabled,
            audio_tracks: vec![],
            subtitle_tracks: vec![],
            audio_pref: cfg.audio_track,
            subtitle_pref: cfg.subtitle_track,
            hwdec_applied: cfg.hwdec,
            pending_action: None,
            skip_intervals: Vec::new(),
            skip_states: Vec::new(),
            skip_prev_pos: 0.0,
            skip_fetch_started: false,
            pending_skip_fetch: None,
            autoplay_cancelled: false,
            last_save: Instant::now(),
            last_saved_position: 0.0,
        };
        if let Some(mpv) = s.mpv() {
            // Preferencias persistentes de audio.
            let _ = mpv.set_f64("volume", s.volume);
            let _ = mpv.set_flag("mute", s.muted);
            let _ = mpv.set_f64("speed", s.speed);
            let _ = mpv.set_flag("pause", false);
        }
        s
    }

    fn mpv(&self) -> Option<Arc<Mpv>> {
        self.engine.mpv()
    }

    pub fn failed_servers(&self) -> &[String] {
        &self.failed
    }

    /// Ajusta preferencias globales (se llaman cuando el usuario las cambia en Ajustes).
    pub fn set_hwdec(&mut self, _enabled: bool) {
        // hwdec se aplica al crear el motor; se marca para la próxima sesión.
        self.hwdec_applied = _enabled;
    }

    // ------------------------------------------------------------ servidores

    /// Registra la lista ordenada de embeds.
    pub fn set_candidates(&mut self, embeds: Vec<Embed>) {
        self.all_candidates = embeds.clone();
        self.pending.clear();
        for e in embeds {
            if !self.tried.contains(&e.url) {
                self.pending.push_back(e);
            }
        }
    }

    /// Resultado de pedir los embeds del episodio (carga inicial o renovación).
    pub fn on_sources_loaded(
        &mut self,
        attempt: u64,
        result: Result<Vec<Embed>, String>,
    ) -> Option<AttemptAction> {
        if attempt != self.attempt {
            return None;
        }
        match result {
            Ok(embeds) => {
                if embeds.is_empty() {
                    self.state = PlaybackState::Error(
                        "El proveedor no ofrece servidores compatibles para este episodio."
                            .to_string(),
                    );
                    return None;
                }
                self.set_candidates(embeds);
                Some(self.next_attempt())
            }
            Err(e) => {
                self.state = PlaybackState::Error(format!(
                    "No se pudieron obtener los servidores del episodio: {e}"
                ));
                None
            }
        }
    }

    /// Prepara un reintento manual desde cero. Devuelve el número de intento para pedir fuentes.
    pub fn prepare_retry(&mut self) -> u64 {
        self.pending.clear();
        self.tried.clear();
        self.failed.clear();
        self.sources_refreshed = false;
        self.current_embed = None;
        self.current_stream = None;
        self.load_started = None;
        self.has_video = false;
        self.buffering = false;
        self.pending_action = None;
        self.attempt += 1;
        self.state = PlaybackState::Resolving;
        self.attempt
    }

    /// Fuerza un servidor concreto elegido por el usuario, conservando la posición.
    pub fn select_candidate(&mut self, embed: Embed) -> AttemptAction {
        if self.last_known_pos > 1.0
            && !(self.duration > 0.0 && self.last_known_pos >= self.duration - 1.0)
        {
            self.pending_resume = Some(self.last_known_pos);
        }
        self.attempt += 1;
        self.current_embed = Some(embed.clone());
        self.current_stream = None;
        self.load_started = None;
        self.has_video = false;
        self.buffering = false;
        self.state = PlaybackState::Resolving;
        AttemptAction::Resolve {
            attempt: self.attempt,
            embed,
        }
    }

    /// Etiqueta legible del servidor actual (para el menú de configuración).
    pub fn current_server_label(&self) -> Option<String> {
        self.current_embed
            .as_ref()
            .map(|e| format!("{} · {}", e.name, e.audio))
    }

    /// Inicia (o continúa) la búsqueda del mejor servidor disponible.
    pub fn next_attempt(&mut self) -> AttemptAction {
        while let Some(embed) = self.pending.pop_front() {
            if self.tried.contains(&embed.url) {
                continue;
            }
            self.tried.insert(embed.url.clone());
            self.attempt += 1;
            self.current_embed = Some(embed.clone());
            self.current_stream = None;
            self.state = PlaybackState::Resolving;
            self.has_video = false;
            self.buffering = false;
            return AttemptAction::Resolve {
                attempt: self.attempt,
                embed,
            };
        }
        if !self.sources_refreshed {
            // Los enlaces de los embeds pueden haber caducado: se piden de nuevo una vez.
            self.sources_refreshed = true;
            self.attempt += 1;
            self.state = PlaybackState::Resolving;
            return AttemptAction::RefreshSources {
                attempt: self.attempt,
            };
        }
        let detail = if self.failed.is_empty() {
            "No se pudo reproducir el episodio.".to_string()
        } else {
            format!(
                "No se pudo reproducir el episodio en ningún servidor compatible ({}). Prueba a reintentar o elige otro episodio.",
                self.failed.join(" · ")
            )
        };
        self.state = PlaybackState::Error(detail);
        self.buffering = false;
        AttemptAction::Failed
    }

    /// Resultado de resolver un embed.
    pub fn on_stream_resolved(
        &mut self,
        attempt: u64,
        embed: &Embed,
        result: Result<ResolvedStream, String>,
    ) -> Option<AttemptAction> {
        if attempt != self.attempt {
            return None;
        }
        match result {
            Ok(stream) => {
                self.load_stream(stream);
                None
            }
            Err(err) => {
                tracing::warn!("no se pudo resolver {}: {}", embed.name, err);
                self.failed
                    .push(format!("{}: {}", embed.name, short_error(&err)));
                Some(self.next_attempt())
            }
        }
    }

    fn load_stream(&mut self, stream: ResolvedStream) {
        let Some(mpv) = self.mpv() else {
            self.state = PlaybackState::Error("El motor de vídeo no está disponible.".into());
            return;
        };
        let start_secs = self.pending_resume.take().unwrap_or(0.0).max(0.0);
        let _ = mpv.set_property_string("referrer", stream.referer.as_deref().unwrap_or(""));
        let _ = mpv.set_property_string(
            "start",
            &if start_secs > 1.0 {
                format!("{start_secs:.3}")
            } else {
                "none".to_string()
            },
        );
        let _ = mpv.set_flag("pause", false);
        let _ = mpv.set_f64("volume", self.volume);
        let _ = mpv.set_flag("mute", self.muted);
        let _ = mpv.set_f64("speed", self.speed);
        tracing::info!(
            "cargando stream {} ({}) → {} (inicio {:.1}s)",
            stream.server,
            stream.audio,
            stream.url,
            start_secs
        );
        self.current_stream = Some(stream.clone());
        self.state = PlaybackState::Loading;
        self.buffering = true;
        self.has_video = false;
        self.paused = false;
        self.position = start_secs;
        self.last_known_pos = start_secs;
        self.skip_prev_pos = start_secs;
        self.load_started = Some(Instant::now());
        self.started_once = false;
        self.audio_tracks.clear();
        self.subtitle_tracks.clear();
        if let Err(e) = mpv.command(&["loadfile", &stream.url, "replace"]) {
            tracing::warn!("loadfile falló: {e}");
            self.failed
                .push(format!("{}: no se pudo iniciar la carga", stream.server));
            // Se propagará en el siguiente update mediante timeout/estado.
            self.load_started = Some(Instant::now() - LOAD_TIMEOUT);
        }
        self.engine.set_video_active(true);
    }

    /// Devuelve la acción pendiente (si un fallo de reproducción cambió de servidor).
    pub fn take_attempt(&mut self) -> Option<AttemptAction> {
        self.pending_action.take()
    }

    fn fallback_from_failure(&mut self, reason: &str) -> Option<AttemptAction> {
        // Conservar la posición alcanzada antes del fallo (si no estaba al final).
        let near_end = self.duration > 0.0 && self.last_known_pos >= self.duration - 1.0;
        if self.last_known_pos > 1.0 && !near_end {
            self.pending_resume = Some(self.last_known_pos);
        }
        if let Some(embed) = &self.current_embed {
            tracing::warn!("servidor {} falló: {}", embed.name, reason);
            self.failed.push(format!("{}: {}", embed.name, reason));
        }
        self.has_video = false;
        self.buffering = false;
        self.load_started = None;
        Some(self.next_attempt())
    }

    // -------------------------------------------------------------- controles

    fn ready(&self) -> bool {
        matches!(self.state, PlaybackState::Playing | PlaybackState::Paused)
    }

    pub fn toggle_pause(&mut self) -> bool {
        if !self.ready() {
            return false;
        }
        let target = !self.paused;
        if let Some(mpv) = self.mpv() {
            if mpv.set_flag("pause", target).is_ok() {
                self.paused = target;
                self.state = if target {
                    PlaybackState::Paused
                } else {
                    PlaybackState::Playing
                };
                return true;
            }
        }
        false
    }

    pub fn replay(&mut self) {
        if self.state == PlaybackState::Ended {
            if let Some(mpv) = self.mpv() {
                let _ = mpv.set_property_string("start", "none");
                let _ = mpv.set_flag("pause", false);
                let _ = mpv.command(&["seek", "0", "absolute+exact"]);
                self.position = 0.0;
                self.last_known_pos = 0.0;
                self.paused = false;
                self.state = PlaybackState::Playing;
                self.engine.set_video_active(true);
            }
        }
    }

    pub fn seek_absolute(&mut self, seconds: f64) {
        if !self.ready() {
            return;
        }
        let dur = if self.duration > 0.0 {
            self.duration
        } else {
            f64::MAX
        };
        let target = seconds.clamp(0.0, (dur - 0.25).max(0.0));
        if let Some(mpv) = self.mpv() {
            if mpv
                .command(&["seek", &format!("{target:.3}"), "absolute+exact"])
                .is_ok()
            {
                self.position = target;
                self.last_known_pos = target;
            }
        }
    }

    pub fn seek_relative(&mut self, delta: f64) {
        if !self.ready() {
            return;
        }
        let base = self.position;
        self.seek_absolute(base + delta);
    }

    /// Cambia el volumen interno de mpv (0–100). Si el usuario sube el volumen estando en
    /// silencio, el audio se restaura de forma coherente; bajarlo no lo reactiva.
    pub fn set_volume(&mut self, volume: f64) {
        let v = volume.clamp(0.0, 100.0);
        let increasing = v > self.volume + 0.01;
        if let Some(mpv) = self.mpv() {
            let _ = mpv.set_f64("volume", v);
            if increasing && self.muted {
                let _ = mpv.set_flag("mute", false);
            }
        }
        self.volume = v;
        if increasing && self.muted {
            self.muted = false;
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        if let Some(mpv) = self.mpv() {
            let _ = mpv.set_flag("mute", muted);
        }
        self.muted = muted;
    }

    pub fn toggle_mute(&mut self) {
        self.set_muted(!self.muted);
    }

    pub fn set_speed(&mut self, speed: f64) {
        let s = speed.clamp(0.25, 3.0);
        if let Some(mpv) = self.mpv() {
            let _ = mpv.set_f64("speed", s);
        }
        self.speed = s;
    }

    pub fn select_audio(&mut self, id: i64) {
        if let Some(mpv) = self.mpv() {
            if mpv.set_property_string("aid", &id.to_string()).is_ok() {
                self.audio_pref = Some(id);
                self.refresh_tracks();
            }
        }
    }

    pub fn select_subtitle(&mut self, id: Option<i64>) {
        if let Some(mpv) = self.mpv() {
            let value = match id {
                Some(i) => i.to_string(),
                None => "no".to_string(),
            };
            if mpv.set_property_string("sid", &value).is_ok() {
                self.subtitle_pref = id;
                self.subtitles_enabled = id.is_some();
                self.refresh_tracks();
            }
        }
    }

    pub fn toggle_subtitles(&mut self) {
        if self.subtitle_tracks.is_empty() {
            return;
        }
        let any_selected = self.subtitle_tracks.iter().any(|t| t.selected);
        if any_selected || self.subtitles_enabled {
            self.select_subtitle(None);
        } else {
            let target = self
                .subtitle_pref
                .filter(|id| self.subtitle_tracks.iter().any(|t| t.id == *id))
                .or_else(|| {
                    self.subtitle_tracks
                        .iter()
                        .find(|t| t.default)
                        .map(|t| t.id)
                })
                .or_else(|| self.subtitle_tracks.first().map(|t| t.id));
            self.select_subtitle(target);
        }
    }

    pub fn has_subtitles(&self) -> bool {
        !self.subtitle_tracks.is_empty()
    }

    fn refresh_tracks(&mut self) {
        let Some(mpv) = self.mpv() else {
            return;
        };
        let Some(stream) = self.current_stream.as_ref() else {
            return;
        };
        let _ = stream;
        let count = mpv.get_i64("track-list/count").unwrap_or(0).clamp(0, 64);
        let mut audio = Vec::new();
        let mut subs = Vec::new();
        for i in 0..count {
            let kind = mpv
                .get_property_string(&format!("track-list/{i}/type"))
                .unwrap_or_default();
            if kind != "audio" && kind != "sub" {
                continue;
            }
            let id = mpv.get_i64(&format!("track-list/{i}/id")).unwrap_or(-1);
            if id < 0 {
                continue;
            }
            let title = mpv
                .get_property_string(&format!("track-list/{i}/title"))
                .unwrap_or_default();
            let lang = mpv
                .get_property_string(&format!("track-list/{i}/lang"))
                .unwrap_or_default();
            let selected = mpv
                .get_flag(&format!("track-list/{i}/selected"))
                .unwrap_or(false);
            let default = mpv
                .get_flag(&format!("track-list/{i}/default"))
                .unwrap_or(false);
            let codec = mpv
                .get_property_string(&format!("track-list/{i}/codec"))
                .unwrap_or_default();
            let label = track_label(&title, &lang, &codec, id);
            let info = TrackInfo {
                id,
                kind: if kind == "audio" {
                    TrackKind::Audio
                } else {
                    TrackKind::Subtitle
                },
                label,
                lang,
                selected,
                default,
            };
            if kind == "audio" {
                audio.push(info);
            } else {
                subs.push(info);
            }
        }
        self.audio_tracks = audio;
        self.subtitle_tracks = subs;
    }

    /// Aplica preferencias de pistas tras cargar el archivo (si existen esas pistas).
    fn apply_track_preferences(&mut self) {
        let Some(mpv) = self.mpv() else {
            return;
        };
        if let Some(id) = self.audio_pref {
            if self.audio_tracks.iter().any(|t| t.id == id) {
                let _ = mpv.set_property_string("aid", &id.to_string());
            } else if !self.audio_tracks.is_empty() && !self.audio_tracks.iter().any(|t| t.selected)
            {
                // Si la pista preferida ya no existe, se usa la pista por defecto del archivo.
                if let Some(t) = self
                    .audio_tracks
                    .iter()
                    .find(|t| t.default)
                    .or_else(|| self.audio_tracks.first())
                {
                    let _ = mpv.set_property_string("aid", &t.id.to_string());
                }
            }
        }
        let sub_id = if !self.subtitles_enabled {
            None
        } else {
            self.subtitle_pref
                .filter(|id| self.subtitle_tracks.iter().any(|t| t.id == *id))
                .or_else(|| {
                    // Si el archivo trae una pista marcada por defecto, se respeta.
                    if self.subtitle_tracks.iter().any(|t| t.selected) {
                        None
                    } else {
                        self.subtitle_tracks
                            .iter()
                            .find(|t| t.default)
                            .or_else(|| self.subtitle_tracks.first())
                            .map(|t| t.id)
                    }
                })
        };
        match sub_id {
            Some(id) => {
                let _ = mpv.set_property_string("sid", &id.to_string());
                self.subtitle_pref = Some(id);
            }
            None => {
                if !self.subtitles_enabled {
                    let _ = mpv.set_property_string("sid", "no");
                }
            }
        }
        if self.subtitle_tracks.is_empty() {
            self.subtitles_enabled = false;
        }
        self.refresh_tracks();
    }

    // ---------------------------------------------------------------- update

    /// Procesa eventos de mpv y refresca el estado. Debe llamarse una vez por frame de UI.
    pub fn update(
        &mut self,
        _now: Instant,
        events: &[MpvEventKind],
        cfg: &Config,
    ) -> SessionSignals {
        let mut sig = SessionSignals::default();
        let mut need_attempt: Option<AttemptAction> = None;
        let mut config_changed = false;

        for ev in events {
            match ev {
                MpvEventKind::FileLoaded => {
                    if matches!(
                        self.state,
                        PlaybackState::Loading | PlaybackState::Resolving
                    ) {
                        let was_paused = self.paused;
                        self.state = if was_paused {
                            PlaybackState::Paused
                        } else {
                            PlaybackState::Playing
                        };
                        self.buffering = false;
                        self.started_once = true;
                        self.load_started = None;
                        self.refresh_tracks();
                        self.apply_track_preferences();
                        tracing::info!(
                            "archivo cargado: pistas audio={} subtítulos={} vo={:?} audio={:?}",
                            self.audio_tracks.len(),
                            self.subtitle_tracks.len(),
                            mpv_opt_prop(self.mpv(), "video-format"),
                            mpv_opt_prop(self.mpv(), "audio-codec")
                        );
                        sig.state_changed = true;
                    }
                }
                MpvEventKind::EndFile { reason, error } => {
                    if *reason == MPV_END_FILE_REASON_EOF {
                        if self.ready() {
                            // Un EOF muy anterior a la duración declarada indica una
                            // interrupción prematura del archivo, no el final natural.
                            let last_pos = self.position.max(self.last_known_pos);
                            let premature = self.current_stream.is_some()
                                && self.duration > 20.0
                                && last_pos < self.duration - 5.0
                                && last_pos < self.duration * 0.9;
                            if premature {
                                tracing::warn!(
                                    "EOF prematuro en {:.1}s de {:.1}s: se cambia de servidor",
                                    last_pos,
                                    self.duration
                                );
                                need_attempt =
                                    self.fallback_from_failure("final inesperado del archivo");
                                sig.state_changed = true;
                            } else {
                                self.state = PlaybackState::Ended;
                                self.paused = false;
                                self.buffering = false;
                                self.position = if self.duration > 0.0 {
                                    self.duration
                                } else {
                                    self.position
                                };
                                self.last_known_pos = self.position;
                                self.engine.set_video_active(false);
                                sig.episode_ended = true;
                                sig.save_progress = true;
                                sig.state_changed = true;
                            }
                        }
                    } else if *reason == MPV_END_FILE_REASON_ERROR && self.current_stream.is_some()
                    {
                        let msg = if *error != 0 {
                            format!("error de reproducción ({error})")
                        } else {
                            "error de reproducción".to_string()
                        };
                        need_attempt = self.fallback_from_failure(&msg);
                        sig.state_changed = true;
                    }
                }
                _ => {}
            }
        }

        if let Some(mpv) = self.mpv() {
            let mpv: &Mpv = &mpv;
            match &self.state {
                PlaybackState::Loading => {
                    // Durante la carga se sondea si ya hay imagen/posición (algunos streams
                    // tardan en emitir FILE_LOADED).
                    if let Some(pos) = mpv.get_f64("time-pos") {
                        self.position = pos.max(0.0);
                        if pos > 0.0 {
                            self.last_known_pos = pos;
                        }
                    }
                    if let Some(dur) = mpv.get_f64("duration") {
                        if dur > 0.0 {
                            self.duration = dur;
                        }
                    }
                    self.poll_video_info(mpv);
                    if self.started_once && self.has_video {
                        self.state = PlaybackState::Playing;
                        self.buffering = false;
                        sig.state_changed = true;
                    }
                    if let Some(started) = self.load_started {
                        if started.elapsed() > LOAD_TIMEOUT {
                            let secs = LOAD_TIMEOUT.as_secs();
                            need_attempt = self.fallback_from_failure(&format!(
                                "tiempo de espera agotado ({secs} s)"
                            ));
                            sig.state_changed = true;
                        }
                    }
                }
                PlaybackState::Playing | PlaybackState::Paused => {
                    if let Some(pos) = mpv.get_f64("time-pos") {
                        self.position = pos.max(0.0);
                        if pos > 0.0 {
                            self.last_known_pos = pos;
                        }
                    }
                    if let Some(dur) = mpv.get_f64("duration") {
                        if dur > 0.0 {
                            self.duration = dur;
                        }
                    }
                    if let Some(paused) = mpv.get_flag("pause") {
                        if paused != self.paused
                            && !mpv.get_flag("paused-for-cache").unwrap_or(false)
                        {
                            self.paused = paused;
                            self.state = if paused {
                                PlaybackState::Paused
                            } else {
                                PlaybackState::Playing
                            };
                            if paused {
                                sig.save_progress = true;
                            }
                            sig.state_changed = true;
                        }
                    }
                    self.buffering = mpv.get_flag("paused-for-cache").unwrap_or(false);
                    self.poll_video_info(mpv);
                    // Sincroniza volumen/silencio si mpv los cambió por otra vía.
                    if let Some(v) = mpv.get_f64("volume") {
                        if (v - self.volume).abs() > 0.01 {
                            self.volume = v;
                            config_changed = true;
                        }
                    }
                    if let Some(m) = mpv.get_flag("mute") {
                        if m != self.muted {
                            self.muted = m;
                            config_changed = true;
                        }
                    }
                    // Refresco de pistas cuando mpv descubre nuevas (HLS puede añadirlas tarde).
                    let count = mpv.get_i64("track-list/count").unwrap_or(0);
                    if count as usize > self.audio_tracks.len() + self.subtitle_tracks.len() {
                        self.refresh_tracks();
                    }
                    // ---- AniSkip: salto automático y supresión tras retroceso manual ----
                    if !self.skip_intervals.is_empty()
                        && self.skip_states.len() == self.skip_intervals.len()
                    {
                        let pos = self.position;
                        // El usuario retrocedió manualmente dentro de un intervalo ya saltado
                        // automáticamente: podrá verlo sin que se vuelva a saltar solo.
                        if pos + 1.5 < self.skip_prev_pos {
                            if let Some(idx) = self.active_interval_index() {
                                if self.skip_states[idx].auto_skipped {
                                    self.skip_states[idx].suppressed = true;
                                }
                            }
                        }
                        if let Some(idx) = self.active_interval_index() {
                            let kind = self.skip_intervals[idx].kind;
                            let st = self.skip_states[idx];
                            if skip_mode_for(kind, cfg) == SkipMode::Auto
                                && matches!(self.state, PlaybackState::Playing)
                                && !self.paused
                                && !self.buffering
                                && !st.skipped
                                && !st.suppressed
                            {
                                let target =
                                    skip_target(&self.skip_intervals[idx], pos, self.duration);
                                if target > pos + 0.2 {
                                    tracing::info!(
                                        "AniSkip: salto automático de {:?} {:.1}s → {:.1}s",
                                        kind,
                                        pos,
                                        target
                                    );
                                    self.seek_absolute(target);
                                    self.skip_states[idx].skipped = true;
                                    self.skip_states[idx].auto_skipped = true;
                                    sig.auto_skipped = Some(kind);
                                    sig.save_progress = true;
                                }
                            }
                        }
                        self.skip_prev_pos = self.position;
                    }
                    // Guardado periódico.
                    if self.last_save.elapsed() >= PROGRESS_SAVE_INTERVAL
                        && (self.position - self.last_saved_position).abs() >= 1.0
                    {
                        sig.save_progress = true;
                    }
                }
                _ => {}
            }
        }

        // AniSkip: se pide una sola vez por sesión, cuando ya se conoce la duración real y
        // con el vídeo ya cargado; nunca retrasa ni bloquea el inicio de la reproducción.
        if !self.skip_fetch_started
            && self.duration >= 10.0
            && matches!(self.state, PlaybackState::Playing | PlaybackState::Paused)
        {
            if let Some(mal_id) = self.ctx.mal_id {
                if self.ctx.episode >= 1 {
                    self.skip_fetch_started = true;
                    self.pending_skip_fetch = Some(SkipFetchRequest {
                        session_id: self.session_id,
                        mal_id,
                        episode: self.ctx.episode,
                        episode_length: self.duration,
                        mal_episode_count: self.ctx.mal_episode_count,
                    });
                }
            }
        }

        if let Some(action) = need_attempt {
            // La capa superior debe ejecutar la acción; se expone mediante `take_attempt`.
            self.pending_action = Some(action);
            sig.state_changed = true;
        }
        if config_changed {
            sig.config_changed = true;
        }
        sig
    }

    fn poll_video_info(&mut self, mpv: &Mpv) {
        let w = mpv.get_i64("dwidth").unwrap_or(0);
        let h = mpv.get_i64("dheight").unwrap_or(0);
        if w > 0 && h > 0 {
            if !self.has_video {
                tracing::info!("vídeo listo: {}x{}", w, h);
            }
            self.has_video = true;
            self.video_width = w;
            self.video_height = h;
            let aspect = w as f32 / h as f32;
            if aspect.is_finite() && aspect > 0.1 {
                self.video_aspect = aspect;
            }
        }
    }

    /// Marca el progreso como guardado (tras persistir en SQLite).
    pub fn mark_saved(&mut self, now: Instant) {
        self.last_save = now;
        self.last_saved_position = self.position;
    }

    /// `true` si el episodio debe marcarse como visto (terminado o casi terminado).
    pub fn is_watched(&self) -> bool {
        if self.state == PlaybackState::Ended {
            return true;
        }
        self.duration > 0.0 && self.position >= self.duration * WATCHED_RATIO
    }

    /// Detiene la reproducción actual (al salir del reproductor o cambiar de episodio).
    pub fn stop(&mut self) {
        if let Some(mpv) = self.mpv() {
            let _ = mpv.command(&["stop"]);
        }
        self.engine.set_video_active(false);
        self.has_video = false;
        self.buffering = false;
        self.state = PlaybackState::Paused;
    }

    /// Construye la actualización de progreso que se persiste en SQLite.
    pub fn progress_update(&self, watched: Option<bool>) -> crate::database::ProgressUpdate {
        let pos = if self.duration > 0.0 {
            self.position.clamp(0.0, self.duration)
        } else {
            self.position.max(0.0)
        };
        crate::database::ProgressUpdate {
            anime_id: self.ctx.anime_id,
            slug: self.ctx.slug.clone(),
            title: self.ctx.title.clone(),
            cover: self.ctx.cover.clone(),
            kind: self.ctx.kind.clone(),
            year: self.ctx.year,
            episode: self.ctx.episode,
            episode_title: self.ctx.episode_title.clone(),
            thumbnail: self.ctx.thumbnail.clone(),
            position: pos,
            duration: self.duration,
            watched,
            episode_count: self.ctx.episode_count,
        }
    }

    // ------------------------------------------------------------- AniSkip

    /// Devuelve la petición de tiempos de salto pendiente (una sola vez por sesión).
    pub fn take_skip_fetch(&mut self) -> Option<SkipFetchRequest> {
        self.pending_skip_fetch.take()
    }

    /// Registra los intervalos validados recibidos de AniSkip (revalidados con la duración
    /// real del vídeo en reproducción).
    pub fn set_skip_result(&mut self, intervals: Vec<SkipInterval>) {
        let validated = validate_skip_intervals(intervals, self.duration);
        if validated.is_empty() {
            self.skip_intervals.clear();
            self.skip_states.clear();
            return;
        }
        tracing::info!(
            "AniSkip: {} intervalo(s) para {} (ep. {}): {:?}",
            validated.len(),
            self.ctx.title,
            self.ctx.episode,
            validated
                .iter()
                .map(|i| (i.kind, i.start, i.end))
                .collect::<Vec<_>>()
        );
        self.skip_states = vec![SkipIntervalState::default(); validated.len()];
        self.skip_intervals = validated;
        self.skip_prev_pos = self.position;
    }

    fn active_interval_index(&self) -> Option<usize> {
        if !matches!(self.state, PlaybackState::Playing | PlaybackState::Paused) {
            return None;
        }
        let pos = self.position;
        self.skip_intervals.iter().position(|iv| iv.contains(pos))
    }

    /// Intervalo activo para el que debe mostrarse el botón flotante "Saltar opening/ending/resumen".
    /// - Manual: visible durante todo el intervalo activo.
    /// - Automático: solo si el vídeo está en pausa (al reanudar se saltará solo); oculto si el
    ///   intervalo ya se saltó o el usuario retrocedió tras un salto automático.
    /// - Desactivado: nunca.
    pub fn skip_button_interval(&self, cfg: &Config) -> Option<SkipInterval> {
        let idx = self.active_interval_index()?;
        let iv = &self.skip_intervals[idx];
        let st = self.skip_states.get(idx).copied().unwrap_or_default();
        match skip_mode_for(iv.kind, cfg) {
            SkipMode::Off => None,
            SkipMode::Manual => Some(iv.clone()),
            SkipMode::Auto => {
                if st.skipped || st.suppressed {
                    None
                } else if self.state == PlaybackState::Playing && !self.paused {
                    // Se saltará automáticamente en cuanto el reproductor actualice el estado.
                    None
                } else {
                    Some(iv.clone())
                }
            }
        }
    }

    /// Salta manualmente el intervalo activo (botón flotante o tecla S). Conserva el estado
    /// de pausa/reproducción porque solo realiza un `seek`. Devuelve el tipo saltado.
    pub fn skip_active(&mut self) -> Option<SkipKind> {
        let idx = self.active_interval_index()?;
        let iv = self.skip_intervals[idx].clone();
        let target = skip_target(&iv, self.position, self.duration);
        if target <= self.position + 0.05 {
            return None;
        }
        tracing::info!(
            "AniSkip: salto manual de {:?} {:.1}s → {:.1}s",
            iv.kind,
            self.position,
            target
        );
        self.seek_absolute(target);
        if let Some(st) = self.skip_states.get_mut(idx) {
            st.skipped = true;
        }
        self.skip_prev_pos = self.position;
        Some(iv.kind)
    }

    /// Segundos restantes para el final real si el componente "Siguiente episodio" debe verse
    /// (últimos 15 s, reproducción automática activa y no cancelada).
    pub fn autoplay_remaining(&self) -> Option<f64> {
        if self.autoplay_cancelled
            || !matches!(self.state, PlaybackState::Playing | PlaybackState::Paused)
        {
            return None;
        }
        if self.duration <= 0.0 || self.position <= 0.0 {
            return None;
        }
        let remaining = self.duration - self.position;
        if (0.05..=15.0).contains(&remaining) {
            Some(remaining)
        } else {
            None
        }
    }

    /// Cancela la reproducción automática para el episodio actual.
    pub fn cancel_autoplay(&mut self) {
        self.autoplay_cancelled = true;
    }

    /// Posición en segundos que la UI debe mostrar como posición actual.
    pub fn display_position(&self) -> f64 {
        if self.duration > 0.0 {
            self.position.clamp(0.0, self.duration)
        } else {
            self.position.max(0.0)
        }
    }
}

/// Destino de un salto: final del intervalo, sin pasarse del final real del vídeo.
fn skip_target(iv: &SkipInterval, position: f64, duration: f64) -> f64 {
    let mut target = iv.end.max(position + 0.25);
    if duration > 0.0 {
        target = target.min((duration - 0.05).max(position + 0.05));
    }
    target
}

fn mpv_opt_prop(mpv: Option<Arc<Mpv>>, name: &str) -> Option<String> {
    mpv.and_then(|m| m.get_property_string(name))
}

fn short_error(err: &str) -> String {
    let cleaned = err.trim();
    let mut chars = cleaned.chars();
    let short: String = chars.by_ref().take(90).collect();
    if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    }
}

fn track_label(title: &str, lang: &str, codec: &str, id: i64) -> String {
    let t = title.trim();
    if !t.is_empty() {
        let extra = if !lang.is_empty() {
            format!(" ({lang})")
        } else {
            String::new()
        };
        return format!("{t}{extra}");
    }
    if !lang.is_empty() {
        return lang_name(lang, codec);
    }
    if !codec.is_empty() {
        return format!("{} {id}", codec.to_ascii_uppercase());
    }
    format!("Pista {id}")
}

fn lang_name(lang: &str, codec: &str) -> String {
    let base = lang
        .split(['-', '_'])
        .next()
        .unwrap_or(lang)
        .to_ascii_lowercase();
    let name = match base.as_str() {
        "es" => "Español",
        "en" => "Inglés",
        "ja" | "jpn" => "Japonés",
        "pt" => "Portugués",
        "fr" => "Francés",
        "de" => "Alemán",
        "it" => "Italiano",
        "ru" => "Ruso",
        "zh" => "Chino",
        "ko" => "Coreano",
        _ => {
            return format!(
                "{lang}{}",
                if codec.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", codec.to_ascii_uppercase())
                }
            )
        }
    };
    if codec.is_empty() {
        name.to_string()
    } else {
        format!("{name} · {}", codec.to_ascii_uppercase())
    }
}
