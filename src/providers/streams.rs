//! Resolución de embeds de AnimeAV1 a URLs multimedia reproducibles por libmpv.
//!
//! Solo se aceptan fuentes que puedan resolverse a un archivo/manifiesto multimedia real
//! mediante HTTP sin navegador. Los hosts que exigen JavaScript, captchas o DRM se
//! descartan explícitamente. Nunca se entrega una página HTML/iframe a libmpv.

use crate::core::errors::{PResult, ProviderError};
use crate::models::{Embed, ResolvedStream, StreamKind};
use crate::providers::StreamProvider;
use crate::services::network::HttpClient;
use async_trait::async_trait;

pub const REF_ANIMEAV1: &str = "https://animeav1.com/";
pub const REF_ZILLA_PLAYER: &str = "https://player.zilla-networks.com/";
pub const REF_MP4UPLOAD: &str = "https://www.mp4upload.com/";
pub const REF_YOURUPLOAD: &str = "https://www.yourupload.com/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerKind {
    Zilla,
    Mp4Upload,
    YourUpload,
    DirectHls,
    DirectMp4,
    Unsupported,
}

impl ServerKind {
    pub fn label(self) -> &'static str {
        match self {
            ServerKind::Zilla | ServerKind::DirectHls => "HLS",
            ServerKind::Mp4Upload => "MP4Upload",
            ServerKind::YourUpload => "YourUpload",
            ServerKind::DirectMp4 => "MP4",
            ServerKind::Unsupported => "No compatible",
        }
    }

    fn priority(self) -> u8 {
        // MP4 directo de MP4Upload es el más fiable sin navegador; HLS (Zilla) queda como
        // alternativa porque su CDN de segmentos puede exigir protección anti-bots.
        match self {
            ServerKind::Mp4Upload => 0,
            ServerKind::YourUpload => 1,
            ServerKind::Zilla => 2,
            ServerKind::DirectHls => 3,
            ServerKind::DirectMp4 => 4,
            ServerKind::Unsupported => 9,
        }
    }

    /// Clave estable para la preferencia de servidor del usuario.
    pub fn pref_key(self) -> &'static str {
        match self {
            ServerKind::Zilla | ServerKind::DirectHls => "HLS",
            ServerKind::Mp4Upload => "MP4Upload",
            ServerKind::YourUpload => "YourUpload",
            ServerKind::DirectMp4 => "MP4",
            ServerKind::Unsupported => "unsupported",
        }
    }
}

/// Clasifica un embed por nombre y URL.
pub fn classify(embed: &Embed) -> ServerKind {
    let name = embed.name.to_ascii_lowercase();
    let host = url::Url::parse(&embed.url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_default();
    let kind = StreamKind::detect(&embed.url);
    if name.contains("zilla") || host.contains("zilla-networks.com") || name == "hls" {
        if kind == StreamKind::Mp4 {
            ServerKind::DirectMp4
        } else {
            ServerKind::Zilla
        }
    } else if name.contains("mp4upload") || host.contains("mp4upload.com") {
        ServerKind::Mp4Upload
    } else if name.contains("yourupload") || host.contains("yourupload.com") {
        ServerKind::YourUpload
    } else if kind == StreamKind::Hls {
        ServerKind::DirectHls
    } else if kind == StreamKind::Mp4 {
        ServerKind::DirectMp4
    } else {
        ServerKind::Unsupported
    }
}

/// Ordena los embeds: audio preferido, servidor preferido (si no es "auto") y fiabilidad.
/// Los embeds no soportados se descartan.
pub fn rank_embeds(embeds: &[Embed], prefer_dub: bool, preferred_server: &str) -> Vec<Embed> {
    let preferred = if preferred_server.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(preferred_server.to_ascii_lowercase())
    };
    let mut ranked: Vec<(u8, u8, usize, Embed)> = embeds
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let kind = classify(e);
            if kind == ServerKind::Unsupported {
                return None;
            }
            let audio_rank = audio_pref_rank(&e.audio, prefer_dub);
            let server_rank = kind.priority();
            let pref_rank = if let Some(p) = &preferred {
                if p == &kind.pref_key().to_ascii_lowercase() {
                    0
                } else {
                    1
                }
            } else {
                0
            };
            Some((pref_rank, audio_rank * 10 + server_rank, idx, e.clone()))
        })
        .collect();
    // El servidor preferido manda sobre el audio; dentro de cada grupo, audio y fiabilidad.
    ranked.sort_by_key(|(pref, a, idx, _)| (*pref, *a, *idx));
    ranked.into_iter().map(|(_, _, _, e)| e).collect()
}

fn audio_pref_rank(audio: &str, prefer_dub: bool) -> u8 {
    let a = audio.to_ascii_uppercase();
    let is_dub = a == "DUB";
    let is_sub = a == "SUB";
    match (prefer_dub, is_sub, is_dub) {
        (false, true, _) => 0,
        (true, _, true) => 0,
        (_, true, _) | (_, _, true) => 1,
        _ => 2,
    }
}

/// Extrae la URL directa del manifiesto HLS a partir del embed de Zilla.
/// `https://player.zilla-networks.com/play/<token>` → `https://player.zilla-networks.com/m3u8/<token>`.
pub fn zilla_m3u8(embed_url: &str) -> Option<String> {
    let parsed = url::Url::parse(embed_url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !host.contains("zilla-networks.com") {
        return None;
    }
    let segs: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        ["play", token] | ["m3u8", token] => {
            if token.len() >= 8
                && token.len() <= 128
                && token.chars().all(|c| c.is_ascii_alphanumeric())
            {
                Some(format!("https://player.zilla-networks.com/m3u8/{token}"))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn html_unescape_basic(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&#x26;", "&")
}

/// Extrae la URL del `<video src="...">` de la página de MP4Upload.
pub fn extract_mp4upload(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("<video") {
        let start = from + rel;
        let tag_end = lower[start..]
            .find('>')
            .map(|i| start + i)
            .unwrap_or(lower.len());
        let tag = &lower[start..tag_end];
        if let Some(srel) = tag.find("src=") {
            let after = start + srel + 4;
            let rest = &html[after..];
            let quote = rest.chars().next()?;
            if quote == '"' || quote == '\'' {
                if let Some(end) = rest[1..].find(quote) {
                    let url = html_unescape_basic(&rest[1..1 + end]);
                    if url.starts_with("http") && !url.contains("about:blank") {
                        return Some(url);
                    }
                }
            }
        }
        from = start + 6;
        if from >= lower.len() {
            break;
        }
    }
    None
}

/// Extrae la URL del `file: '...'` de la configuración de JWPlayer en YourUpload (y similares).
pub fn extract_yourupload(html: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some(rel) = html[from..].find("file:") {
        let mut i = from + rel + 5;
        let bytes = html.as_bytes();
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i] as char;
        if quote == '\'' || quote == '"' {
            let start = i + 1;
            if let Some(end_rel) = html[start..].find(quote) {
                let url = html_unescape_basic(&html[start..start + end_rel]);
                if url.starts_with("http")
                    && !url.contains(char::is_whitespace)
                    && !url.contains(".png")
                    && !url.contains(".jpg")
                {
                    return Some(url);
                }
                from = start + end_rel;
                continue;
            }
            return None;
        }
        from = i;
    }
    None
}

pub struct EmbedStreamProvider {
    http: HttpClient,
}

impl EmbedStreamProvider {
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }

    async fn resolve_zilla(&self, embed: &Embed) -> PResult<ResolvedStream> {
        let m3u8 = zilla_m3u8(&embed.url)
            .ok_or_else(|| ProviderError::Parse("identificador de Zilla inválido".into()))?;
        // 1) Manifiesto HLS disponible y válido.
        let playlist = self
            .http
            .get_text(&m3u8, &[("Referer", REF_ZILLA_PLAYER), ("Accept", "*/*")])
            .await?;
        if !playlist.trim_start().starts_with("#EXTM3U") {
            return Err(ProviderError::Parse("manifiesto HLS inválido".into()));
        }
        // 2) Comprobación real de disponibilidad: el primer segmento también debe responder.
        //    Si el CDN de segmentos exige navegador/anti-bots, la fuente se descarta aquí.
        let base = url::Url::parse(&m3u8).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let first_segment = playlist
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .and_then(|l| base.join(l).ok());
        let Some(seg_url) = first_segment else {
            return Err(ProviderError::Parse("manifiesto HLS sin segmentos".into()));
        };
        self.http
            .probe_media(seg_url.as_str(), Some(REF_ZILLA_PLAYER), false)
            .await
            .map_err(|_| ProviderError::Api {
                status: 403,
                message: "segmentos HLS no disponibles sin navegador".into(),
            })?;
        Ok(ResolvedStream {
            server: "HLS".into(),
            url: m3u8,
            referer: Some(REF_ZILLA_PLAYER.into()),
            user_agent: None,
            audio: embed.audio.to_ascii_uppercase(),
            is_hls: true,
        })
    }

    async fn resolve_mp4upload(&self, embed: &Embed) -> PResult<ResolvedStream> {
        let html = self
            .http
            .get_text(
                &embed.url,
                &[
                    ("Referer", REF_ANIMEAV1),
                    ("Accept", "text/html,application/xhtml+xml"),
                ],
            )
            .await?;
        let url = extract_mp4upload(&html).ok_or(ProviderError::NoSource)?;
        self.http
            .probe_media(&url, Some(REF_MP4UPLOAD), false)
            .await?;
        Ok(ResolvedStream {
            server: "MP4Upload".into(),
            url,
            referer: Some(REF_MP4UPLOAD.into()),
            user_agent: None,
            audio: embed.audio.to_ascii_uppercase(),
            is_hls: false,
        })
    }

    async fn resolve_yourupload(&self, embed: &Embed) -> PResult<ResolvedStream> {
        let html = self
            .http
            .get_text(
                &embed.url,
                &[
                    ("Referer", REF_ANIMEAV1),
                    ("Accept", "text/html,application/xhtml+xml"),
                ],
            )
            .await?;
        let url = extract_yourupload(&html).ok_or(ProviderError::NoSource)?;
        self.http
            .probe_media(&url, Some(REF_YOURUPLOAD), false)
            .await?;
        Ok(ResolvedStream {
            server: "YourUpload".into(),
            url,
            referer: Some(REF_YOURUPLOAD.into()),
            user_agent: None,
            audio: embed.audio.to_ascii_uppercase(),
            is_hls: false,
        })
    }

    async fn resolve_direct(&self, embed: &Embed, is_hls: bool) -> PResult<ResolvedStream> {
        if embed.direct {
            // El agregador ya entrega una URL multimedia directa: no se abre como página.
            let kind = StreamKind::detect(&embed.url);
            if kind == StreamKind::Unknown && !embed.url.contains(".m3u8") {
                return Err(ProviderError::Parse("URL directa no reconocida".into()));
            }
            return Ok(ResolvedStream {
                server: embed.name.clone(),
                url: embed.url.clone(),
                referer: embed.referer.clone(),
                user_agent: embed.user_agent.clone(),
                audio: embed.audio.to_ascii_uppercase(),
                is_hls,
            });
        }
        let server = if is_hls { "HLS" } else { "MP4" };
        self.http
            .probe_media(&embed.url, Some(REF_ANIMEAV1), is_hls)
            .await?;
        Ok(ResolvedStream {
            server: server.into(),
            url: embed.url.clone(),
            referer: Some(REF_ANIMEAV1.into()),
            user_agent: None,
            audio: embed.audio.to_ascii_uppercase(),
            is_hls,
        })
    }
}

#[async_trait]
impl StreamProvider for EmbedStreamProvider {
    async fn resolve(&self, embed: &Embed) -> PResult<ResolvedStream> {
        // Los streams directos de proveedores externos ya vienen resueltos por el addon.
        if embed.direct {
            let is_hls = StreamKind::detect(&embed.url) == StreamKind::Hls
                || embed.url.contains(".m3u8")
                || classify(embed) == ServerKind::Zilla;
            return self.resolve_direct(embed, is_hls).await;
        }
        match classify(embed) {
            ServerKind::Zilla => self.resolve_zilla(embed).await,
            ServerKind::DirectHls => self.resolve_direct(embed, true).await,
            ServerKind::Mp4Upload => self.resolve_mp4upload(embed).await,
            ServerKind::YourUpload => self.resolve_yourupload(embed).await,
            ServerKind::DirectMp4 => self.resolve_direct(embed, false).await,
            ServerKind::Unsupported => Err(ProviderError::Unsupported(embed.name.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embed(name: &str, url: &str, audio: &str) -> Embed {
        Embed {
            name: name.into(),
            url: url.into(),
            audio: audio.into(),
            direct: false,
            referer: None,
            user_agent: None,
            language: String::new(),
            quality: String::new(),
        }
    }

    #[test]
    fn deriva_m3u8_de_zilla() {
        assert_eq!(
            zilla_m3u8("https://player.zilla-networks.com/play/3fa64c76d8358351a2c35cc631ad7f4e")
                .as_deref(),
            Some("https://player.zilla-networks.com/m3u8/3fa64c76d8358351a2c35cc631ad7f4e")
        );
        assert!(zilla_m3u8("https://player.zilla-networks.com/play/short").is_none());
        assert!(zilla_m3u8("https://evil.example/play/3fa64c76d8358351a2c35cc631ad7f4e").is_none());
    }

    #[test]
    fn extrae_mp4_de_pagina_real_mp4upload() {
        let html = include_str!("../../tests/fixtures/embed_mp4upload.html");
        let url = extract_mp4upload(html).expect("url mp4");
        assert!(url.starts_with("https://"), "{url}");
        assert!(url.ends_with("/video.mp4"), "{url}");
    }

    #[test]
    fn extrae_mp4_de_pagina_real_yourupload() {
        let html = include_str!("../../tests/fixtures/embed_yourupload.html");
        let url = extract_yourupload(html).expect("url mp4");
        assert!(url.starts_with("https://vidcache.net"), "{url}");
        assert!(url.ends_with("/video.mp4"), "{url}");
    }

    #[test]
    fn rechaza_html_sin_video() {
        assert!(extract_mp4upload("<html><body>Not found</body></html>").is_none());
        assert!(extract_yourupload("<html>file: '/images/watermark.png'</html>").is_none());
    }

    #[test]
    fn ordena_embeds_por_audio_y_servidor() {
        let embeds = vec![
            embed("Voe", "https://voe.sx/e/abc", "SUB"),
            embed(
                "HLS",
                "https://player.zilla-networks.com/play/3fa64c76d8358351a2c35cc631ad7f4e",
                "DUB",
            ),
            embed("MP4Upload", "https://www.mp4upload.com/embed-x.html", "SUB"),
            embed(
                "HLS",
                "https://player.zilla-networks.com/play/ae8dbf546d9c503ffba750add380655e",
                "SUB",
            ),
            embed("Byse", "https://byselapuix.com/e/abc", "SUB"),
        ];
        let ranked = rank_embeds(&embeds, false, "auto");
        assert_eq!(ranked.len(), 3);
        // MP4Upload es la fuente preferida (HLS de Zilla puede exigir navegador).
        assert_eq!(ranked[0].name, "MP4Upload");
        assert_eq!(ranked[0].audio, "SUB");
        assert_eq!(ranked[1].name, "HLS");
        assert_eq!(ranked[1].audio, "SUB");
        assert_eq!(ranked[2].audio, "DUB");

        let ranked_dub = rank_embeds(&embeds, true, "auto");
        assert_eq!(ranked_dub[0].audio, "DUB");

        let prefer_hls = rank_embeds(&embeds, false, "HLS");
        assert_eq!(prefer_hls[0].name, "HLS");
    }

    #[test]
    fn clasifica_por_nombre_y_host() {
        assert_eq!(
            classify(&embed(
                "HLS",
                "https://player.zilla-networks.com/play/aaaaaaaaaaaaaaaa",
                "SUB"
            )),
            ServerKind::Zilla
        );
        assert_eq!(
            classify(&embed(
                "Servidor X",
                "https://www.mp4upload.com/embed-abc.html",
                "SUB"
            )),
            ServerKind::Mp4Upload
        );
        assert_eq!(
            classify(&embed(
                "Directo",
                "https://cdn.example/video/index.m3u8",
                "SUB"
            )),
            ServerKind::DirectHls
        );
        assert_eq!(
            classify(&embed("Voe", "https://voe.sx/e/abc", "SUB")),
            ServerKind::Unsupported
        );
    }
}
