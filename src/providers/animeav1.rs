//! Proveedor principal: API no oficial de AnimeAV1.
//!
//! Endpoints verificados (2026-12-31) — ver AGENTS.md:
//! - `GET /search/by-url?url=<catálogo>` (catálogo, filtros, búsqueda y paginación)
//! - `GET /search?query=&page=` (búsqueda simple, respaldo)
//! - `POST /search/by-filter?order=&page=` (filtros, respaldo)
//! - `GET /anime/{slug}` (ficha)
//! - `GET /anime/{slug}/{episode}` (embeds del episodio)
//! - `GET /list/latest-episodes` (últimos episodios)

use crate::core::errors::{PResult, ProviderError};
use crate::models::{AnimeDetail, EpisodeRelease, EpisodeSources, SearchPage};
use crate::providers::{CatalogProvider, CatalogQuery, EpisodeProvider};
use crate::services::network::{HttpClient, API_BASE, SITE_BASE};
use async_trait::async_trait;
use serde::Deserialize;

pub const MIN_YEAR: i32 = 1990;
pub const MAX_YEAR: i32 = 2026;

/// Géneros reales del catálogo (slug, etiqueta en español).
pub const GENRES: &[(&str, &str)] = &[
    ("accion", "Acción"),
    ("aventura", "Aventura"),
    ("ciencia-ficcion", "Ciencia ficción"),
    ("comedia", "Comedia"),
    ("deportes", "Deportes"),
    ("drama", "Drama"),
    ("fantasia", "Fantasía"),
    ("misterio", "Misterio"),
    ("recuentos-de-la-vida", "Recuentos de la vida"),
    ("romance", "Romance"),
    ("seinen", "Seinen"),
    ("shoujo", "Shoujo"),
    ("shounen", "Shounen"),
    ("sobrenatural", "Sobrenatural"),
    ("suspenso", "Suspenso"),
    ("terror", "Terror"),
    ("antropomorfico", "Antropomórfico"),
    ("artes-marciales", "Artes marciales"),
    ("carreras", "Carreras"),
    ("detectives", "Detectives"),
    ("ecchi", "Ecchi"),
    ("elenco-adulto", "Elenco adulto"),
    ("escolares", "Escolares"),
    ("espacial", "Espacial"),
    ("gore", "Gore"),
    ("gourmet", "Gourmet"),
    ("harem", "Harem"),
    ("historico", "Histórico"),
    ("idols-hombre", "Idols hombre"),
    ("idols-mujer", "Idols mujer"),
    ("infantil", "Infantil"),
    ("isekai", "Isekai"),
    ("josei", "Josei"),
    ("juegos-estrategia", "Juegos de estrategia"),
    ("mahou-shoujo", "Mahou shoujo"),
    ("mecha", "Mecha"),
    ("militar", "Militar"),
    ("mitologia", "Mitología"),
    ("musica", "Música"),
    ("parodia", "Parodia"),
    ("psicologico", "Psicológico"),
    ("samurai", "Samurái"),
    ("shoujo-ai", "Shoujo ai"),
    ("shounen-ai", "Shounen ai"),
    ("superpoderes", "Superpoderes"),
    ("vampiros", "Vampiros"),
];

pub const CATEGORIES: &[(&str, &str)] = &[
    ("tv-anime", "TV Anime"),
    ("pelicula", "Película"),
    ("especial", "Especial"),
    ("ova", "OVA"),
    ("ona", "ONA"),
];

pub const STATUSES: &[(&str, &str)] = &[
    ("emision", "En emisión"),
    ("finalizado", "Finalizado"),
    ("proximamente", "Próximamente"),
];

pub const ORDERS: &[(&str, &str)] = &[
    ("default", "Relevancia"),
    ("popular", "Popularidad"),
    ("score", "Puntuación"),
    ("title", "Título"),
    ("latest_added", "Últimos añadidos"),
    ("latest_released", "Últimos estrenos"),
];

#[derive(Clone)]
pub struct AnimeAv1Provider {
    http: HttpClient,
}

#[derive(Debug, Deserialize)]
struct ApiEnvelope<T> {
    #[serde(default)]
    success: bool,
    data: Option<T>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LatestRaw {
    title: String,
    number: i32,
    #[serde(default)]
    cover: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    url: String,
}

impl AnimeAv1Provider {
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }

    /// Construye la URL pública del catálogo con los filtros reales del sitio.
    pub fn build_catalog_url(q: &CatalogQuery) -> String {
        let mut url = url::Url::parse(&format!("{SITE_BASE}/catalogo")).expect("url base válida");
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("page", &q.page.max(1).to_string());
            if !q.order.is_empty() {
                pairs.append_pair("order", &q.order);
            }
            if !q.status.is_empty() {
                pairs.append_pair("status", &q.status);
            }
            if !q.genre.is_empty() {
                pairs.append_pair("genre", &q.genre);
            }
            if !q.category.is_empty() {
                pairs.append_pair("category", &q.category);
            }
            if let Some(y) = q.min_year {
                pairs.append_pair("minYear", &y.to_string());
            }
            if let Some(y) = q.max_year {
                pairs.append_pair("maxYear", &y.to_string());
            }
            if !q.search.trim().is_empty() {
                pairs.append_pair("search", q.search.trim());
            }
        }
        url.to_string()
    }

    async fn by_url(&self, site_url: &str) -> PResult<SearchPage> {
        let url = reqwest::Url::parse_with_params(
            &format!("{API_BASE}/search/by-url"),
            &[("url", site_url)],
        )
        .map_err(|e| ProviderError::Parse(e.to_string()))?;
        let env: ApiEnvelope<SearchPage> = self.http.get_json(url.as_str()).await?;
        Self::unwrap(env)
    }

    async fn by_filter(&self, q: &CatalogQuery) -> PResult<SearchPage> {
        #[derive(serde::Serialize)]
        struct Body<'a> {
            types: Vec<&'a str>,
            genres: Vec<&'a str>,
            statuses: Vec<&'a str>,
        }
        let body = Body {
            types: if q.category.is_empty() {
                vec![]
            } else {
                vec![q.category.as_str()]
            },
            genres: if q.genre.is_empty() {
                vec![]
            } else {
                vec![q.genre.as_str()]
            },
            statuses: if q.status.is_empty() {
                vec![]
            } else {
                vec![q.status.as_str()]
            },
        };
        let order = if q.order.is_empty() {
            "default"
        } else {
            q.order.as_str()
        };
        let url = format!(
            "{API_BASE}/search/by-filter?order={order}&page={}",
            q.page.max(1)
        );
        let env: ApiEnvelope<SearchPage> = self.http.post_json(&url, &body).await?;
        Self::unwrap(env)
    }

    fn unwrap<T>(env: ApiEnvelope<T>) -> PResult<T> {
        if env.success {
            env.data
                .ok_or_else(|| ProviderError::Parse("respuesta sin datos".into()))
        } else {
            Err(ProviderError::Api {
                status: 400,
                message: env
                    .message
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| "la API rechazó la petición".into()),
            })
        }
    }

    /// Convierte la respuesta cruda de últimos episodios en el modelo de la app.
    pub fn parse_latest(items: Vec<serde_json::Value>) -> Vec<EpisodeRelease> {
        let mut out = Vec::new();
        for item in items {
            let Ok(raw) = serde_json::from_value::<LatestRaw>(item) else {
                continue;
            };
            let (anime_slug, url_ep) = parse_media_url(&raw.url);
            let anime_slug = if anime_slug.is_empty() {
                // Respaldo: el slug del episodio termina en "-<número>".
                let suffix = format!("-{}", raw.number);
                raw.slug
                    .strip_suffix(&suffix)
                    .unwrap_or(&raw.slug)
                    .to_string()
            } else {
                anime_slug
            };
            if anime_slug.is_empty() {
                continue;
            }
            let number = url_ep.unwrap_or(raw.number);
            out.push(EpisodeRelease {
                anime_title: clean_text(&raw.title),
                anime_slug,
                number,
                episode_slug: raw.slug,
                cover: raw.cover,
                url: raw.url,
            });
        }
        out
    }
}

/// Extrae `(slug_anime, número)` de `https://animeav1.com/media/<slug>/<número>`.
pub fn parse_media_url(url: &str) -> (String, Option<i32>) {
    let Some(rest) = url.split("/media/").nth(1) else {
        return (String::new(), None);
    };
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let slug = parts.next().unwrap_or("").to_string();
    let number = parts.next().and_then(|n| n.parse::<i32>().ok());
    (slug, number)
}

/// Limpia entidades HTML básicas y espacios repetidos de títulos y sinopsis.
pub fn clean_text(raw: &str) -> String {
    let decoded = raw
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("\r\n", "\n");
    decoded.trim().to_string()
}

fn clean_detail(mut d: AnimeDetail) -> AnimeDetail {
    d.title = clean_text(&d.title);
    d.synopsis = clean_text(&d.synopsis);
    d.genres = d.genres.into_iter().map(|g| clean_text(&g)).collect();
    d.alternative_titles = d
        .alternative_titles
        .into_iter()
        .map(|t| clean_text(&t))
        .filter(|t| !t.is_empty())
        .collect();
    for e in &mut d.episodes {
        if let Some(t) = &e.title {
            e.title = Some(clean_text(t));
        }
    }
    d.related.sort_by_key(|r| r.year);
    d
}

#[async_trait]
impl CatalogProvider for AnimeAv1Provider {
    async fn catalog_page(&self, query: &CatalogQuery) -> PResult<SearchPage> {
        let site_url = Self::build_catalog_url(query);
        match self.by_url(&site_url).await {
            Ok(page) => Ok(page),
            Err(ProviderError::NotFound { .. }) => Ok(SearchPage {
                current_page: query.page.max(1),
                total_pages: 0,
                total_results: 0,
                has_next_page: false,
                ..Default::default()
            }),
            Err(primary_err) => {
                // Respaldo 1: búsqueda simple si solo hay texto.
                if !query.search.trim().is_empty()
                    && query.min_year.is_none()
                    && query.max_year.is_none()
                {
                    if let Ok(page) = self.search(query.search.trim(), query.page.max(1)).await {
                        return Ok(page);
                    }
                }
                // Respaldo 2: /search/by-filter (sin filtro de año).
                if query.min_year.is_none()
                    && query.max_year.is_none()
                    && query.search.trim().is_empty()
                {
                    if let Ok(page) = self.by_filter(query).await {
                        return Ok(page);
                    }
                }
                Err(primary_err)
            }
        }
    }

    async fn search(&self, text: &str, page: u32) -> PResult<SearchPage> {
        let url = reqwest::Url::parse_with_params(
            &format!("{API_BASE}/search"),
            &[("query", text), ("page", &page.max(1).to_string())],
        )
        .map_err(|e| ProviderError::Parse(e.to_string()))?;
        match self
            .http
            .get_json::<ApiEnvelope<SearchPage>>(url.as_str())
            .await
        {
            Ok(env) => Self::unwrap(env),
            Err(ProviderError::NotFound { .. }) => Ok(SearchPage {
                current_page: page.max(1),
                ..Default::default()
            }),
            Err(e) => Err(e),
        }
    }

    async fn latest_episodes(&self) -> PResult<Vec<EpisodeRelease>> {
        let url = format!("{API_BASE}/list/latest-episodes");
        let env: ApiEnvelope<Vec<serde_json::Value>> = self.http.get_json(&url).await?;
        let items = Self::unwrap(env)?;
        Ok(Self::parse_latest(items))
    }
}

#[async_trait]
impl EpisodeProvider for AnimeAv1Provider {
    async fn detail(&self, slug: &str) -> PResult<AnimeDetail> {
        let url = format!("{API_BASE}/anime/{}", urlencoding_path(slug));
        let env: ApiEnvelope<AnimeDetail> = match self.http.get_json(&url).await {
            Ok(env) => env,
            Err(ProviderError::NotFound { .. }) => {
                return Err(ProviderError::NotFound { status: 404 })
            }
            Err(e) => return Err(e),
        };
        Ok(clean_detail(Self::unwrap(env)?))
    }

    async fn episode_sources(&self, slug: &str, episode: i32) -> PResult<EpisodeSources> {
        let url = format!("{API_BASE}/anime/{}/{}", urlencoding_path(slug), episode);
        let env: ApiEnvelope<EpisodeSources> = match self.http.get_json(&url).await {
            Ok(env) => env,
            Err(ProviderError::NotFound { .. }) => {
                return Err(ProviderError::NotFound { status: 404 })
            }
            Err(e) => return Err(e),
        };
        let mut sources = Self::unwrap(env)?;
        sources.title = clean_text(&sources.title);
        Ok(sources)
    }
}

fn urlencoding_path(segment: &str) -> String {
    // Los slugs son ASCII (`[a-z0-9-]`); se codifican caracteres inseguros por seguridad.
    let mut out = String::with_capacity(segment.len());
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construye_url_de_catalogo_con_filtros_reales() {
        let q = CatalogQuery {
            search: "one piece".into(),
            genre: "accion".into(),
            category: "tv-anime".into(),
            status: "emision".into(),
            min_year: Some(2020),
            max_year: Some(2026),
            order: "score".into(),
            page: 3,
        };
        let url = AnimeAv1Provider::build_catalog_url(&q);
        assert!(url.starts_with("https://animeav1.com/catalogo?"));
        assert!(url.contains("page=3"));
        assert!(url.contains("order=score"));
        assert!(url.contains("status=emision"));
        assert!(url.contains("genre=accion"));
        assert!(url.contains("category=tv-anime"));
        assert!(url.contains("minYear=2020"));
        assert!(url.contains("maxYear=2026"));
        assert!(url.contains("search=one+piece") || url.contains("search=one%20piece"));
    }

    #[test]
    fn parsea_url_de_episodio() {
        assert_eq!(
            parse_media_url("https://animeav1.com/media/sudachi-no-maoujou/1"),
            ("sudachi-no-maoujou".to_string(), Some(1))
        );
        assert_eq!(
            parse_media_url("https://animeav1.com/media/one-piece/1180"),
            ("one-piece".to_string(), Some(1180))
        );
        assert_eq!(
            parse_media_url("https://example.com/x"),
            (String::new(), None)
        );
    }

    #[test]
    fn limpia_entidades_html() {
        assert_eq!(
            clean_text("  Tom &amp; Jerry &quot;x&quot;  "),
            "Tom & Jerry \"x\""
        );
    }

    #[test]
    fn parsea_ultimos_episodios_reales() {
        let fixture = include_str!("../../tests/fixtures/latest.json");
        let env: ApiEnvelope<Vec<serde_json::Value>> = serde_json::from_str(fixture).unwrap();
        let items = AnimeAv1Provider::unwrap(env).unwrap();
        let rel = AnimeAv1Provider::parse_latest(items);
        assert!(!rel.is_empty());
        assert_eq!(rel[0].anime_slug, "sudachi-no-maoujou");
        assert_eq!(rel[0].number, 1);
        assert_eq!(rel[0].anime_title, "Sudachi no Maoujou");
    }

    #[test]
    fn parsea_ficha_real() {
        let fixture = include_str!("../../tests/fixtures/anime_naruto.json");
        let env: ApiEnvelope<AnimeDetail> = serde_json::from_str(fixture).unwrap();
        let d = AnimeAv1Provider::unwrap(env).unwrap();
        assert_eq!(d.id, 190);
        assert_eq!(d.slug, "naruto");
        assert_eq!(d.mal_id, Some(20));
        assert_eq!(d.episodes.len(), 220);
        assert_eq!(d.year, Some(2002));
        assert!(d
            .related
            .iter()
            .any(|r| r.slug == "naruto-shippuuden" && r.is_season()));
    }

    #[test]
    fn parsea_embeds_reales() {
        let fixture = include_str!("../../tests/fixtures/episode_naruto_1.json");
        let env: ApiEnvelope<EpisodeSources> = serde_json::from_str(fixture).unwrap();
        let s = AnimeAv1Provider::unwrap(env).unwrap();
        assert_eq!(s.number, 1);
        assert!(s.embeds.iter().any(|e| e.name == "HLS" && e.audio == "SUB"));
        assert!(s.embeds.iter().any(|e| e.name == "HLS" && e.audio == "DUB"));
        assert!(s.embeds.iter().all(|e| e.url.starts_with("https://")));
    }
}
