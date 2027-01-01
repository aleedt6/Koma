//! Cliente nativo del protocolo JSON de complementos de Stremio (manifest, catalog, meta y
//! stream) para el agregador público AnimES, que reúne AnimeAV1, Henaojara, TioAnime,
//! Latanime, PorygonSubs y Apotoxin Fansub.
//!
//! Solo se consume HTTP/JSON con `reqwest`/`serde`; nunca se instala Stremio ni se ejecuta
//! código de los complementos. Las respuestas `stream` se convierten en fuentes directas
//! reproducibles por libmpv (se descartan entradas sin URL multimedia directa, torrents o
//! páginas HTML).

use crate::core::errors::{PResult, ProviderError};
use crate::models::{normalize_title, AniMeta, AnimeDetail, CatalogItem, Embed, EpisodeRef};
use crate::services::network::HttpClient;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;

pub const STREMIO_BASE_URL: &str = "https://eb33844c60da-animeflv-stremio-addon.baby-beamup.club";
pub const STREMIO_ADDON_ID: &str = "com.animeflv.stremio.addon";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

/// Proveedor externo expuesto por el addon (catálogo + ficha + streams).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalProvider {
    pub key: &'static str,
    pub label: &'static str,
    /// `id` del catálogo para búsquedas en el manifest.
    pub catalog_id: &'static str,
    /// `type` del catálogo de búsqueda en el manifest.
    pub catalog_type: &'static str,
}

/// Proveedores con catálogo y metadatos verificados en el addon AnimES (2027-01-01).
pub const EXTERNAL_PROVIDERS: [ExternalProvider; 4] = [
    ExternalProvider {
        key: "tioanime",
        label: "TioAnime",
        catalog_id: "tioanime",
        catalog_type: "TioAnime",
    },
    ExternalProvider {
        key: "henaojara",
        label: "Henaojara",
        catalog_id: "henaojara",
        catalog_type: "Henaojara",
    },
    ExternalProvider {
        key: "latanime",
        label: "Latanime",
        catalog_id: "latanime",
        catalog_type: "Latanime",
    },
    ExternalProvider {
        key: "porygonsubs",
        label: "PorygonSubs",
        catalog_id: "porygonsubs",
        catalog_type: "PorygonSubs",
    },
];

pub fn provider_by_key(key: &str) -> Option<&'static ExternalProvider> {
    EXTERNAL_PROVIDERS.iter().find(|p| p.key == key)
}

pub fn provider_slug(provider_key: &str, provider_id: &str) -> String {
    format!("{provider_key}:{provider_id}")
}

/// Separa un slug de proveedor externo (`tioanime:slug`) en `(proveedor, id)`.
pub fn split_external_slug(slug: &str) -> Option<(&'static ExternalProvider, &str)> {
    let (key, id) = slug.split_once(':')?;
    let provider = provider_by_key(key)?;
    if id.is_empty() {
        return None;
    }
    Some((provider, id))
}

pub fn is_external_slug(slug: &str) -> bool {
    split_external_slug(slug).is_some()
}

fn hash64(text: &str) -> u64 {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    let out = h.finalize();
    u64::from_be_bytes([
        out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7],
    ])
}

/// Identificador sintético positivo y estable para entradas de proveedores externos.
/// Vive en un rango alto para no chocar con los `anime_id` pequeños de AnimeAV1.
pub fn synthetic_id(scope: &str) -> i64 {
    (0x2000_0000_0000_0000u64 | (hash64(scope) & 0x1FFF_FFFF_FFFF_FFFF)) as i64
}

pub fn catalog_item_id(provider_key: &str, provider_id: &str) -> i64 {
    synthetic_id(&format!("catalog|{provider_key}|{provider_id}"))
}

/// Identidad canónica para la ficha: mismo título normalizado, año y formato comparten
/// `anime_id` entre proveedores (el progreso no depende del proveedor).
pub fn canonical_detail_id(title: &str, year: Option<i32>, kind: &str) -> i64 {
    synthetic_id(&format!(
        "anime|{}|{}|{}",
        catalog_dedupe_key(title),
        year.map(|y| y.to_string()).unwrap_or_default(),
        normalize_title(kind)
    ))
}

pub fn kind_from_stremio(kind: &str) -> &'static str {
    match kind.trim().to_ascii_lowercase().as_str() {
        "series" | "tv" | "anime" => "TV Anime",
        "movie" | "film" => "Película",
        _ => "",
    }
}

/// Año a partir de `releaseInfo` del addon (`2023`, `2023-2024`, etc.).
pub fn parse_year_from_release(release: &str) -> Option<i32> {
    let digits: String = release
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() == 4 {
        let year: i32 = digits.parse().ok()?;
        if (1900..=2200).contains(&year) {
            return Some(year);
        }
    }
    None
}

/// Clave de comparación de títulos para deduplicar catálogo entre proveedores. Quita
/// sufijos de idioma añadidos por algunos catálogos («Latino», «Castellano»…).
pub fn catalog_dedupe_key(title: &str) -> String {
    let norm = normalize_title(title);
    let mut tokens: Vec<&str> = norm.split_whitespace().collect();
    while let Some(last) = tokens.last().copied() {
        if matches!(
            last,
            "latino" | "castellano" | "latam" | "dub" | "sub" | "espanol" | "audio"
        ) {
            tokens.pop();
        } else {
            break;
        }
    }
    tokens.join(" ")
}

/// Combina listas de catálogo conservando el orden de llegada y eliminando duplicados por
/// título normalizado (la primera fuente gana; los resultados nativos van primero).
pub fn merge_catalog_items(lists: Vec<Vec<CatalogItem>>) -> Vec<CatalogItem> {
    let mut seen_keys = std::collections::HashSet::new();
    let mut seen_slugs = std::collections::HashSet::new();
    let mut out = Vec::new();
    for list in lists {
        for item in list {
            let key = catalog_dedupe_key(&item.title);
            let key = if key.is_empty() {
                item.slug.clone()
            } else {
                key
            };
            if !seen_slugs.insert(item.slug.clone()) || !seen_keys.insert(key) {
                continue;
            }
            out.push(item);
        }
    }
    out
}

fn encode_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ------------------------------------------------------------------ JSON del addon

#[derive(Debug, Clone, Deserialize)]
pub struct AddonManifest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub catalogs: Vec<AddonCatalog>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddonCatalog {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogResponse {
    #[serde(default)]
    metas: Vec<CatalogMeta>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogMeta {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub poster: String,
    #[serde(default)]
    pub background: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct MetaResponse {
    #[serde(default)]
    meta: StremioMeta,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct StremioMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub poster: String,
    #[serde(default)]
    pub background: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "releaseInfo", default)]
    pub release_info: String,
    #[serde(default)]
    pub alternative_titles: Vec<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub website: String,
    #[serde(default)]
    pub videos: Vec<StremioVideo>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct StremioVideo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub season: Option<i32>,
    #[serde(default)]
    pub episode: Option<i32>,
    #[serde(default)]
    pub number: Option<i32>,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub available: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct StreamResponse {
    #[serde(default)]
    streams: Vec<AddonStream>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AddonStream {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub behavior_hints: Option<AddonBehaviorHints>,
    #[serde(default)]
    pub badges: Vec<AddonBadge>,
    #[serde(default)]
    pub yt_id: Option<String>,
    #[serde(default)]
    pub info_hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AddonBehaviorHints {
    #[serde(default)]
    pub proxy_headers: Option<AddonProxyHeaders>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AddonProxyHeaders {
    #[serde(default)]
    pub request: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AddonBadge {
    #[serde(default)]
    pub label: String,
}

/// Convierte una entrada de catálogo del addon en el modelo de catálogo de Koma.
pub fn catalog_item_from_meta(provider: &ExternalProvider, meta: CatalogMeta) -> CatalogItem {
    let cover = if meta.poster.is_empty() {
        meta.background
    } else {
        meta.poster
    };
    let raw_id = meta
        .id
        .strip_prefix(&format!("{}:", provider.key))
        .unwrap_or(&meta.id);
    CatalogItem {
        id: catalog_item_id(provider.key, raw_id),
        title: meta.name.trim().to_string(),
        cover,
        synopsis: String::new(),
        slug: provider_slug(provider.key, raw_id),
        kind: kind_from_stremio(&meta.kind).to_string(),
        url: String::new(),
    }
}

/// Construye la ficha de un anime de un proveedor externo a partir de `meta` del addon.
pub fn meta_to_detail(
    _provider: &ExternalProvider,
    provider_id: &str,
    slug: &str,
    meta: &StremioMeta,
) -> AnimeDetail {
    let year = parse_year_from_release(&meta.release_info);
    let kind = kind_from_stremio(&meta.kind).to_string();
    let title = if meta.name.trim().is_empty() {
        provider_id.to_string()
    } else {
        meta.name.trim().to_string()
    };
    let mut episodes: Vec<EpisodeRef> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for video in &meta.videos {
        if video.available == Some(false) {
            continue;
        }
        let Some(number) = video.episode.or(video.number).filter(|n| *n > 0) else {
            continue;
        };
        if !seen.insert(number) {
            continue;
        }
        episodes.push(EpisodeRef {
            number,
            slug: format!("{slug}:{number}"),
            thumbnail: video.thumbnail.clone(),
            url: video.id.clone(),
            title: None,
        });
    }
    episodes.sort_by_key(|e| e.number);
    let cover = if meta.poster.is_empty() {
        meta.background.clone()
    } else {
        meta.poster.clone()
    };
    AnimeDetail {
        id: canonical_detail_id(&title, year, &kind),
        title,
        slug: slug.to_string(),
        alternative_titles: meta.alternative_titles.clone(),
        status: String::new(),
        rating: None,
        kind,
        cover,
        synopsis: meta.description.trim().to_string(),
        genres: meta.genres.clone(),
        year,
        start_date: None,
        end_date: None,
        mal_id: None,
        mature: false,
        votes: None,
        episodes,
        url: meta.website.clone(),
        related: Vec::new(),
        next_airing_episode: None,
    }
}

/// Metadatos complementarios construidos con los datos reales del addon (sin inventar).
pub fn meta_to_anime_meta(meta: &StremioMeta, episodes: usize) -> AniMeta {
    let year = parse_year_from_release(&meta.release_info);
    let non_empty = |s: &str| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    };
    AniMeta {
        anilist_id: 0,
        mal_id: None,
        title_romaji: non_empty(&meta.name),
        title_english: None,
        title_native: None,
        synonyms: meta.alternative_titles.clone(),
        banner: non_empty(&meta.background),
        cover: non_empty(&meta.poster),
        description: non_empty(&meta.description),
        genres: meta.genres.clone(),
        score: None,
        year,
        status: None,
        episodes: if episodes > 0 {
            Some(episodes as i32)
        } else {
            None
        },
        duration: None,
        format: Some(meta.kind.to_ascii_uppercase()).filter(|s| !s.is_empty()),
        studios: Vec::new(),
        relations: Vec::new(),
    }
}

fn split_texts(stream: &AddonStream) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = &stream.name {
        parts.push(name.clone());
    }
    if let Some(desc) = &stream.description {
        parts.push(desc.clone());
    }
    for b in &stream.badges {
        parts.push(b.label.clone());
    }
    parts.join(" ")
}

/// Idioma del stream a partir de los distintivos reales del addon (banderas/texto).
pub fn detect_language(text: &str) -> &'static str {
    let lower = text.to_lowercase();
    if lower.contains("castellano") || text.contains("🇪🇸DUB") || lower.contains("spa-es") {
        "castellano"
    } else if text.contains("🇲🇽")
        || lower.contains("latino")
        || lower.contains("latam")
        || lower.contains("mexic")
    {
        "latino"
    } else if lower.contains("dub") || lower.contains("doblaje") || lower.contains("doblado") {
        "dub"
    } else {
        // Subtitulado (incluye banderas 🇯🇵/🇪🇸SUB y textos «subtitulado»/«sub»).
        "sub"
    }
}

/// Calidad declarada en el nombre/descripción del stream, si existe realmente.
pub fn detect_quality(text: &str) -> String {
    let lower = text.to_lowercase();
    for (needle, label) in [
        ("2160p", "2160p"),
        ("4k", "2160p"),
        ("1440p", "1440p"),
        ("1080p", "1080p"),
        ("720p", "720p"),
        ("480p", "480p"),
    ] {
        if lower.contains(needle) {
            return label.to_string();
        }
    }
    String::new()
}

fn is_direct_media_url(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return false;
    }
    let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    [".mp4", ".m3u8", ".webm", ".mkv", ".mov"]
        .iter()
        .any(|ext| path.ends_with(ext))
}

/// Convierte un stream del addon en `Embed` directo para libmpv. Descarta torrents,
/// YouTube y cualquier URL que no sea multimedia directa.
pub fn addon_stream_to_embed(stream: &AddonStream) -> Option<Embed> {
    if stream.yt_id.is_some() || stream.info_hash.is_some() {
        return None;
    }
    let url = stream.url.as_deref()?.trim();
    if !is_direct_media_url(url) {
        return None;
    }
    let name_lines: Vec<&str> = stream
        .name
        .as_deref()
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let display_name = match name_lines.as_slice() {
        [] => "Proveedor externo".to_string(),
        [one] => (*one).to_string(),
        [provider, rest @ ..] => format!("{provider} · {}", rest.join(" · ")),
    };
    let text = split_texts(stream);
    let language = detect_language(&text);
    let audio = if matches!(language, "latino" | "castellano" | "dub") {
        "DUB"
    } else {
        "SUB"
    };
    let headers = stream
        .behavior_hints
        .as_ref()
        .and_then(|h| h.proxy_headers.as_ref())
        .map(|p| &p.request);
    let header = |key: &str| {
        headers.and_then(|m| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.clone())
                .filter(|v| !v.trim().is_empty())
        })
    };
    Some(Embed {
        name: display_name,
        url: url.to_string(),
        audio: audio.to_string(),
        direct: true,
        referer: header("Referer"),
        user_agent: header("User-Agent"),
        language: language.to_string(),
        quality: detect_quality(&text),
    })
}

pub fn parse_catalog_metas(json: &str) -> PResult<Vec<CatalogMeta>> {
    let resp: CatalogResponse = serde_json::from_str(json)
        .map_err(|_| ProviderError::Parse("catálogo del addon inválido".into()))?;
    Ok(resp.metas)
}

pub fn parse_meta(json: &str) -> PResult<StremioMeta> {
    let resp: MetaResponse = serde_json::from_str(json)
        .map_err(|_| ProviderError::Parse("ficha del addon inválida".into()))?;
    if resp.meta.name.trim().is_empty() && resp.meta.id.trim().is_empty() {
        return Err(ProviderError::NotFound { status: 404 });
    }
    Ok(resp.meta)
}

pub fn parse_streams(json: &str) -> PResult<Vec<AddonStream>> {
    let resp: StreamResponse = serde_json::from_str(json)
        .map_err(|_| ProviderError::Parse("streams del addon inválidos".into()))?;
    Ok(resp.streams)
}

/// Convierte la respuesta JSON de streams del addon en embeds directos únicos.
pub fn embeds_from_streams_json(json: &str) -> PResult<Vec<Embed>> {
    let streams = parse_streams(json)?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for s in &streams {
        if let Some(embed) = addon_stream_to_embed(s) {
            if seen.insert(embed.url.clone()) {
                out.push(embed);
            }
        }
    }
    Ok(out)
}

/// Cliente HTTP del addon Stremio.
#[derive(Clone)]
pub struct StremioAddon {
    http: HttpClient,
    base: String,
}

impl StremioAddon {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base: STREMIO_BASE_URL.to_string(),
        }
    }

    #[cfg(test)]
    pub fn with_base(http: HttpClient, base: &str) -> Self {
        Self {
            http,
            base: base.trim_end_matches('/').to_string(),
        }
    }

    async fn get_text(&self, url: &str) -> PResult<String> {
        let headers = [
            ("Accept", "application/json"),
            (
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/131.0.0.0 Safari/537.36",
            ),
        ];
        for attempt in 0..2u8 {
            let fut = self.http.get_text(url, &headers);
            let result = match tokio::time::timeout(REQUEST_TIMEOUT, fut).await {
                Ok(res) => res,
                Err(_) => Err(ProviderError::Timeout),
            };
            match result {
                Ok(text) => return Ok(text),
                Err(e) if attempt == 0 => {
                    let retriable = matches!(e, ProviderError::Timeout | ProviderError::Network(_));
                    if retriable {
                        tokio::time::sleep(Duration::from_millis(350)).await;
                        continue;
                    }
                    return Err(e);
                }
                Err(e) => return Err(e),
            }
        }
        Err(ProviderError::Timeout)
    }

    pub async fn fetch_manifest(&self) -> PResult<AddonManifest> {
        let text = self
            .get_text(&format!("{}/manifest.json", self.base))
            .await?;
        serde_json::from_str(&text)
            .map_err(|_| ProviderError::Parse("manifest del addon inválido".into()))
    }

    pub async fn search_catalog(
        &self,
        provider: &ExternalProvider,
        query: &str,
    ) -> PResult<Vec<CatalogItem>> {
        let url = format!(
            "{}/catalog/{}/{}/search={}.json",
            self.base,
            provider.catalog_type,
            provider.catalog_id,
            encode_segment(query.trim())
        );
        let text = self.get_text(&url).await?;
        let metas = parse_catalog_metas(&text)?;
        Ok(metas
            .into_iter()
            .filter(|m| !m.id.is_empty())
            .map(|m| catalog_item_from_meta(provider, m))
            .collect())
    }

    pub async fn genre_catalog(
        &self,
        provider: &ExternalProvider,
        genre: &str,
    ) -> PResult<Vec<CatalogItem>> {
        let url = format!(
            "{}/catalog/Anime/{}|genres/genre={}.json",
            self.base,
            provider.catalog_id,
            encode_segment(genre.trim())
        );
        let text = self.get_text(&url).await?;
        let metas = parse_catalog_metas(&text)?;
        Ok(metas
            .into_iter()
            .filter(|m| !m.id.is_empty())
            .map(|m| catalog_item_from_meta(provider, m))
            .collect())
    }

    pub async fn onair_catalog(&self, provider: &ExternalProvider) -> PResult<Vec<CatalogItem>> {
        let url = format!(
            "{}/catalog/Anime/{}|onair.json",
            self.base, provider.catalog_id
        );
        let text = self.get_text(&url).await?;
        let metas = parse_catalog_metas(&text)?;
        Ok(metas
            .into_iter()
            .filter(|m| !m.id.is_empty())
            .map(|m| catalog_item_from_meta(provider, m))
            .collect())
    }

    pub async fn meta(&self, provider_key: &str, provider_id: &str) -> PResult<StremioMeta> {
        let url = format!(
            "{}/meta/series/{}:{}.json",
            self.base,
            provider_key,
            encode_segment(provider_id)
        );
        let text = self.get_text(&url).await?;
        parse_meta(&text)
    }

    pub async fn streams(
        &self,
        provider_key: &str,
        provider_id: &str,
        episode: i32,
    ) -> PResult<Vec<AddonStream>> {
        let url = format!(
            "{}/stream/series/{}:{}:{}.json",
            self.base,
            provider_key,
            encode_segment(provider_id),
            episode
        );
        let text = self.get_text(&url).await?;
        parse_streams(&text)
    }

    /// Embeds directos listos para libmpv para un episodio de una entrada del addon.
    pub async fn episode_embeds(
        &self,
        provider_key: &str,
        provider_id: &str,
        episode: i32,
    ) -> PResult<Vec<Embed>> {
        let url = format!(
            "{}/stream/series/{}:{}:{}.json",
            self.base,
            provider_key,
            encode_segment(provider_id),
            episode
        );
        let text = self.get_text(&url).await?;
        embeds_from_streams_json(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_catalogo_real_de_tioanime() {
        let json = include_str!("../../tests/fixtures/stremio_catalog_tioanime.json");
        let metas = parse_catalog_metas(json).expect("catálogo válido");
        assert_eq!(metas.len(), 2);
        let provider = provider_by_key("tioanime").unwrap();
        let items: Vec<CatalogItem> = metas
            .into_iter()
            .map(|m| catalog_item_from_meta(provider, m))
            .collect();
        assert_eq!(items[0].slug, "tioanime:sousou-no-frieren");
        assert_eq!(items[0].title, "Sousou no Frieren");
        assert!(items[0].cover.starts_with("https://tioanime.com/"));
        assert_eq!(items[0].kind, "TV Anime");
        assert_eq!(items[1].slug, "tioanime:sousou-no-frieren-2nd-season");
    }

    #[test]
    fn parsea_ficha_real_y_episodios() {
        let json = include_str!("../../tests/fixtures/stremio_meta_tioanime.json");
        let meta = parse_meta(json).expect("ficha válida");
        let provider = provider_by_key("tioanime").unwrap();
        assert_eq!(meta.genres.len(), 4);
        let detail = meta_to_detail(
            provider,
            "sousou-no-frieren",
            "tioanime:sousou-no-frieren",
            &meta,
        );
        assert_eq!(detail.title, "Sousou no Frieren");
        assert_eq!(detail.year, Some(2023));
        assert_eq!(detail.kind, "TV Anime");
        assert_eq!(detail.episodes.len(), 3);
        assert_eq!(detail.episodes[0].number, 26);
        assert_eq!(detail.episodes[2].number, 28);
        assert_eq!(detail.episodes[2].slug, "tioanime:sousou-no-frieren:28");
        assert!(!detail.synopsis.is_empty());
        assert!(detail.id > 0);
        let anilist_like = meta_to_anime_meta(&meta, detail.episodes.len());
        assert!(anilist_like.banner.is_some() || anilist_like.cover.is_some());
        assert_eq!(anilist_like.episodes, Some(3));
    }

    #[test]
    fn convierte_streams_reales_en_embeds_directos() {
        let json = include_str!("../../tests/fixtures/stremio_stream_animeav1.json");
        let embeds = embeds_from_streams_json(json).expect("streams válidos");
        assert_eq!(embeds.len(), 4);
        assert!(embeds
            .iter()
            .all(|e| e.direct && e.url.starts_with("https://")));
        assert_eq!(embeds[0].name, "AnimeAV1 · YourUpload");
        assert_eq!(embeds[0].audio, "SUB");
        assert_eq!(embeds[0].language, "sub");
        assert!(embeds[0]
            .referer
            .as_deref()
            .unwrap()
            .contains("yourupload.com"));
        assert!(embeds[0].user_agent.is_some());
        assert_eq!(embeds[2].audio, "DUB");
        assert_eq!(embeds[2].language, "latino");
        assert_eq!(embeds[3].name, "TioAnime · YourUpload");
    }

    #[test]
    fn rechaza_streams_no_reproducibles() {
        let torrent = AddonStream {
            info_hash: Some("abc".into()),
            url: None,
            ..Default::default()
        };
        assert!(addon_stream_to_embed(&torrent).is_none());
        let html = AddonStream {
            url: Some("https://example.com/embed/abc".into()),
            name: Some("AnimeAV1\nVoe".into()),
            ..Default::default()
        };
        assert!(addon_stream_to_embed(&html).is_none());
        let yt = AddonStream {
            yt_id: Some("abc".into()),
            url: Some("https://example.com/video.mp4".into()),
            ..Default::default()
        };
        assert!(addon_stream_to_embed(&yt).is_none());
    }

    #[test]
    fn detecta_idioma_y_calidad() {
        assert_eq!(detect_language("Latanime MP4Upload 🔊 🇲🇽DUB"), "latino");
        assert_eq!(detect_language("Latanime MP4Upload 🔊 🇪🇸DUB"), "castellano");
        assert_eq!(detect_language("PorygonSubs MP4Upload 🔊 🇯🇵 🇪🇸SUB"), "sub");
        assert_eq!(detect_quality("PorygonSubs 1080p MP4"), "1080p");
        assert_eq!(detect_quality("sin calidad declarada"), "");
    }

    #[test]
    fn ids_estables_y_dedupe_entre_proveedores() {
        let a = canonical_detail_id("Sousou no Frieren", Some(2023), "TV Anime");
        let b = canonical_detail_id("Sousou no Frieren", Some(2023), "TV Anime");
        let c = canonical_detail_id("Sousou no Frieren 2nd Season", Some(2024), "TV Anime");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a > 0);
        let item = |slug: &str, title: &str| CatalogItem {
            id: 1,
            title: title.into(),
            cover: String::new(),
            synopsis: String::new(),
            slug: slug.into(),
            kind: "TV Anime".into(),
            url: String::new(),
        };
        let merged = merge_catalog_items(vec![
            vec![item("native", "Sousou no Frieren")],
            vec![
                item("tioanime:sousou-no-frieren", "Sousou no Frieren"),
                item("latanime:grotesqqque-latino", "GROTESQQQUE Latino"),
            ],
            vec![item("latanime:grotesqqque", "GROTESQQQUE")],
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].slug, "native");
        assert_eq!(merged[1].slug, "latanime:grotesqqque-latino");
        assert!(is_external_slug("tioanime:abc"));
        assert!(!is_external_slug("sousou-no-frieren"));
        let (p, id) = split_external_slug("henaojara:sousou-no-frieren").unwrap();
        assert_eq!(p.key, "henaojara");
        assert_eq!(id, "sousou-no-frieren");
    }
}
