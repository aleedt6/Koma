//! Preferencias del usuario (persistidas en SQLite, tabla `settings`).

use serde::{Deserialize, Serialize};

/// Comportamiento de AniSkip para cada tipo de contenido saltable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkipMode {
    /// Muestra un botón flotante durante el intervalo (predeterminado).
    #[default]
    Manual,
    /// Salta automáticamente al entrar en el intervalo.
    Auto,
    /// No ofrece saltos para este tipo.
    Off,
}

impl SkipMode {
    pub fn label(self) -> &'static str {
        match self {
            SkipMode::Manual => "Manual",
            SkipMode::Auto => "Automático",
            SkipMode::Off => "Desactivado",
        }
    }

    pub fn from_index(i: usize) -> SkipMode {
        match i {
            1 => SkipMode::Auto,
            2 => SkipMode::Off,
            _ => SkipMode::Manual,
        }
    }

    pub fn index(self) -> usize {
        match self {
            SkipMode::Manual => 0,
            SkipMode::Auto => 1,
            SkipMode::Off => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Reduce o elimina animaciones decorativas.
    pub reduced_motion: bool,
    /// Reproduce automáticamente el siguiente episodio al terminar.
    pub autoplay_next: bool,
    /// Preferir audio doblado (DUB) sobre subtitulado (SUB). Compatibilidad histórica.
    pub prefer_dub: bool,
    /// Idioma preferido: "" (heredado de `prefer_dub`), "sub", "latino", "castellano",
    /// "original" o "dub".
    pub audio_language: String,
    /// Aceptar otro idioma cuando el preferido no está disponible.
    pub accept_other_audio: bool,
    /// Calidad preferida: "auto", "480p", "720p", "1080p", "1440p" o "2160p".
    pub preferred_quality: String,
    /// Servidor preferido: "auto", "HLS", "MP4Upload", "YourUpload"...
    pub preferred_server: String,
    /// Volumen 0-100.
    pub volume: f64,
    pub muted: bool,
    /// Velocidad de reproducción.
    pub speed: f64,
    /// Subtítulos activados (tecla C).
    pub subtitles_enabled: bool,
    /// Pista de subtítulos preferida (id de mpv). `None` = automática.
    pub subtitle_track: Option<i64>,
    /// Pista de audio preferida (id de mpv). `None` = automática.
    pub audio_track: Option<i64>,
    /// Decodificación por hardware (auto-safe) cuando esté disponible.
    pub hwdec: bool,
    /// Límite de la caché de imágenes en RAM (MB).
    pub image_cache_mb: usize,
    /// Descargas simultáneas máximas.
    pub max_downloads: usize,
    /// Segundos mínimos de reproducción para ofrecer "Continuar".
    pub resume_threshold_secs: f64,
    /// Tamaño de ventana recordado (puntos lógicos).
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
    /// Última sección abierta ("home", "explore", "mylist").
    pub last_section: String,
    /// AniSkip: saltar openings (manual / automático / desactivado).
    pub skip_openings: SkipMode,
    /// AniSkip: saltar endings.
    pub skip_endings: SkipMode,
    /// AniSkip: saltar recapitulaciones.
    pub skip_recaps: SkipMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            autoplay_next: true,
            prefer_dub: false,
            audio_language: String::new(),
            accept_other_audio: true,
            preferred_quality: "auto".into(),
            preferred_server: "auto".into(),
            volume: 100.0,
            muted: false,
            speed: 1.0,
            subtitles_enabled: true,
            subtitle_track: None,
            audio_track: None,
            hwdec: true,
            image_cache_mb: 128,
            max_downloads: 6,
            resume_threshold_secs: 8.0,
            window_width: 1440.0,
            window_height: 900.0,
            window_maximized: false,
            last_section: "home".into(),
            skip_openings: SkipMode::Manual,
            skip_endings: SkipMode::Manual,
            skip_recaps: SkipMode::Manual,
        }
    }
}

impl Config {
    pub fn clamp(&mut self) {
        self.volume = self.volume.clamp(0.0, 100.0);
        self.speed = self.speed.clamp(0.25, 3.0);
        self.image_cache_mb = self.image_cache_mb.clamp(32, 1024);
        self.max_downloads = self.max_downloads.clamp(2, 12);
        self.resume_threshold_secs = self.resume_threshold_secs.clamp(0.0, 120.0);
        self.window_width = self.window_width.clamp(960.0, 3840.0);
        self.window_height = self.window_height.clamp(600.0, 2160.0);
        if self.preferred_server.is_empty() {
            self.preferred_server = "auto".into();
        }
        // Migración del ajuste histórico Subtitulado/Doblado al idioma preferido.
        if self.audio_language.is_empty() {
            self.audio_language = if self.prefer_dub {
                "latino".into()
            } else {
                "sub".into()
            };
        }
        if !matches!(
            self.audio_language.as_str(),
            "auto" | "sub" | "latino" | "castellano" | "original" | "dub"
        ) {
            self.audio_language = "sub".into();
        }
        if !matches!(
            self.preferred_quality.as_str(),
            "auto" | "480p" | "720p" | "1080p" | "1440p" | "2160p"
        ) {
            self.preferred_quality = "auto".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_por_defecto_razonables() {
        let c = Config::default();
        assert_eq!(c.volume, 100.0);
        assert!(c.autoplay_next);
        assert!(!c.reduced_motion);
        assert_eq!(c.preferred_server, "auto");
    }

    #[test]
    fn clamp_limita_rangos() {
        let mut c = Config {
            volume: 500.0,
            speed: 99.0,
            image_cache_mb: 1,
            ..Default::default()
        };
        c.clamp();
        assert_eq!(c.volume, 100.0);
        assert_eq!(c.speed, 3.0);
        assert_eq!(c.image_cache_mb, 32);
    }

    #[test]
    fn deserializa_campos_faltantes_con_default() {
        let mut c: Config = serde_json::from_str(r#"{"volume": 42.0}"#).unwrap();
        assert_eq!(c.volume, 42.0);
        assert_eq!(c.preferred_server, "auto");
        // Los ajustes de AniSkip son Manual por defecto.
        assert_eq!(c.skip_openings, SkipMode::Manual);
        assert_eq!(c.skip_endings, SkipMode::Manual);
        assert_eq!(c.skip_recaps, SkipMode::Manual);
        c.clamp();
        assert_eq!(c.audio_language, "sub");
        assert_eq!(c.preferred_quality, "auto");
        assert!(c.accept_other_audio);
        // Un ajuste histórico con audio doblado se migra a español latino.
        let mut old: Config = serde_json::from_str(r#"{"prefer_dub": true}"#).unwrap();
        old.clamp();
        assert_eq!(old.audio_language, "latino");
    }

    #[test]
    fn modos_de_salto_se_serializan_y_conservan() {
        let c = Config {
            skip_openings: SkipMode::Auto,
            skip_endings: SkipMode::Off,
            ..Default::default()
        };
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.skip_openings, SkipMode::Auto);
        assert_eq!(back.skip_endings, SkipMode::Off);
        assert_eq!(back.skip_recaps, SkipMode::Manual);
        assert_eq!(SkipMode::from_index(1), SkipMode::Auto);
        assert_eq!(SkipMode::Off.index(), 2);
    }
}
