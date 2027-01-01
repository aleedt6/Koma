//! Fuentes de un episodio: embeds del proveedor y streams ya resueltos.

use serde::{Deserialize, Serialize};

/// Fuente reproducible candidata: embeds de AnimeAV1 y streams directos de otros
/// proveedores (addon Stremio / agregador).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Embed {
    pub name: String,
    pub url: String,
    #[serde(rename = "type", default)]
    pub audio: String,
    /// Stream ya resuelto (no requiere abrir una página de embed).
    #[serde(default)]
    pub direct: bool,
    /// Cabecera `Referer` necesaria para el stream directo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referer: Option<String>,
    /// `User-Agent` recomendado por el proveedor para el stream directo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Idioma real cuando el proveedor lo distingue: sub, latino, castellano, dub, original.
    #[serde(default)]
    pub language: String,
    /// Calidad declarada por la fuente (480p, 720p, 1080p...), vacía si no se conoce.
    #[serde(default)]
    pub quality: String,
}

impl Embed {
    /// Idioma efectivo para ordenar: el declarado o, si falta, el derivado de SUB/DUB.
    pub fn effective_language(&self) -> &str {
        if !self.language.is_empty() {
            return &self.language;
        }
        if self.audio.eq_ignore_ascii_case("DUB") {
            "dub"
        } else if self.audio.eq_ignore_ascii_case("SUB") {
            "sub"
        } else {
            ""
        }
    }
}

/// Respuesta de `GET /anime/{slug}/{episode}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeSources {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub number: i32,
    #[serde(default)]
    pub embeds: Vec<Embed>,
    #[serde(default)]
    pub downloads: Vec<Embed>,
}

impl EpisodeSources {
    /// Embeds agrupados por preferencia de audio (SUB primero por defecto).
    pub fn ordered_embeds(&self, prefer_dub: bool) -> Vec<Embed> {
        let mut out: Vec<Embed> = self.embeds.clone();
        let rank = |audio: &str| -> u8 {
            let is_dub = audio.eq_ignore_ascii_case("DUB");
            match (prefer_dub, is_dub) {
                (false, false) => 0,
                (true, true) => 0,
                (false, true) => 1,
                (true, false) => 1,
            }
        };
        out.sort_by_key(|e| rank(&e.audio));
        out
    }
}

/// Resultado de resolver un embed a una URL multimedia reproducible.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResolvedStream {
    /// Nombre visible del servidor ("HLS", "MP4Upload", "YourUpload"...).
    pub server: String,
    /// URL directa de vídeo (m3u8, mp4...) válida para libmpv.
    pub url: String,
    /// Cabecera `Referer` necesaria para reproducir.
    pub referer: Option<String>,
    /// `User-Agent` recomendado por la fuente directa.
    #[serde(default)]
    pub user_agent: Option<String>,
    /// Tipo de audio: "SUB" o "DUB".
    pub audio: String,
    /// `true` si es un manifiesto HLS.
    pub is_hls: bool,
}

impl ResolvedStream {
    pub fn label(&self) -> String {
        if self.audio.is_empty() {
            self.server.clone()
        } else {
            format!("{} · {}", self.server, self.audio)
        }
    }
}

/// Fases del estado de resolución/análisis de un episodio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Hls,
    Mp4,
    Unknown,
}

impl StreamKind {
    pub fn detect(url: &str) -> Self {
        let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
        if path.ends_with(".m3u8") {
            Self::Hls
        } else if path.ends_with(".mp4") || path.ends_with(".webm") || path.ends_with(".mkv") {
            Self::Mp4
        } else {
            Self::Unknown
        }
    }
}
