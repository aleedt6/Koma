//! Proveedor de metadatos complementarios: AniList GraphQL.
//!
//! Se consulta por `idMal` (identificador estable que entrega AnimeAV1) y el resultado
//! se valida en `services::search::validate_meta` antes de usarse.

use crate::core::errors::{PResult, ProviderError};
use crate::models::{AniMeta, AniRelation, AnimeDetail};
use crate::providers::{MetaSearchHit, MetadataProvider};
use crate::services::network::{HttpClient, BROWSER_UA};
use crate::services::search::validate_meta;
use async_trait::async_trait;
use serde::Deserialize;

const ANILIST_ENDPOINT: &str = "https://graphql.anilist.co";

const MEDIA_QUERY: &str = r#"
query ($idMal: Int) {
  Media(idMal: $idMal, type: ANIME) {
    id
    idMal
    title { romaji english native }
    synonyms
    bannerImage
    coverImage { extraLarge large }
    description(asHtml: false)
    genres
    averageScore
    seasonYear
    status
    episodes
    duration
    format
    isAdult
    studios(isMain: true) { nodes { name } }
    relations {
      edges {
        relationType(version: 2)
        node {
          id
          idMal
          type
          format
          seasonYear
          title { romaji english }
          coverImage { large }
        }
      }
    }
  }
}
"#;

const SEARCH_QUERY: &str = r#"
query ($search: String, $perPage: Int) {
  Page(page: 1, perPage: $perPage) {
    media(search: $search, type: ANIME) {
      idMal
      title { romaji english }
    }
  }
}
"#;

#[derive(Clone)]
pub struct AniListProvider {
    http: HttpClient,
}

#[derive(Debug, Deserialize)]
struct GqlError {
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: Option<u16>,
}

#[derive(Debug, Deserialize)]
struct GqlResponse<T> {
    data: Option<T>,
    errors: Option<Vec<GqlError>>,
}

#[derive(Debug, Deserialize)]
struct MediaData {
    #[serde(rename = "Media")]
    media: Option<GqlMedia>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlMedia {
    #[serde(default)]
    id: i64,
    #[serde(default, rename = "idMal")]
    id_mal: Option<i64>,
    #[serde(default)]
    title: Option<GqlTitle>,
    #[serde(default)]
    synonyms: Vec<String>,
    #[serde(default)]
    banner_image: Option<String>,
    #[serde(default)]
    cover_image: Option<GqlCover>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    average_score: Option<i32>,
    #[serde(default)]
    season_year: Option<i32>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    episodes: Option<i32>,
    #[serde(default)]
    duration: Option<i32>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    is_adult: bool,
    #[serde(default)]
    studios: Option<GqlStudios>,
    #[serde(default)]
    relations: Option<GqlRelations>,
}

#[derive(Debug, Deserialize, Default)]
struct GqlTitle {
    #[serde(default)]
    romaji: Option<String>,
    #[serde(default)]
    english: Option<String>,
    #[serde(default)]
    native: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct GqlCover {
    #[serde(default)]
    extra_large: Option<String>,
    #[serde(default)]
    large: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct GqlStudios {
    #[serde(default)]
    nodes: Vec<GqlStudio>,
}

#[derive(Debug, Deserialize, Default)]
struct GqlStudio {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize, Default)]
struct GqlRelations {
    #[serde(default)]
    edges: Vec<GqlEdge>,
}

#[derive(Debug, Deserialize, Default)]
struct GqlEdge {
    #[serde(default, rename = "relationType")]
    relation_type: String,
    #[serde(default)]
    node: Option<GqlNode>,
}

#[derive(Debug, Deserialize, Default)]
struct GqlNode {
    #[serde(default)]
    id: i64,
    #[serde(default, rename = "idMal")]
    id_mal: Option<i64>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    season_year: Option<i32>,
    #[serde(default)]
    title: Option<GqlTitle>,
    #[serde(default)]
    cover_image: Option<GqlCover>,
}

#[derive(Debug, Deserialize)]
struct SearchData {
    #[serde(rename = "Page")]
    page: Option<SearchPageGql>,
}

#[derive(Debug, Deserialize)]
struct SearchPageGql {
    #[serde(default)]
    media: Vec<SearchMedia>,
}

#[derive(Debug, Deserialize)]
struct SearchMedia {
    #[serde(default, rename = "idMal")]
    id_mal: Option<i64>,
    #[serde(default)]
    title: Option<GqlTitle>,
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl AniListProvider {
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }

    async fn post_graphql<T: for<'de> Deserialize<'de>>(
        &self,
        query: &str,
        variables: serde_json::Value,
    ) -> PResult<Option<T>> {
        let body = serde_json::json!({ "query": query, "variables": variables });
        let resp = self
            .http
            .raw()
            .post(ANILIST_ENDPOINT)
            .header("Accept", "application/json")
            .header("User-Agent", BROWSER_UA)
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    ProviderError::Timeout
                } else {
                    ProviderError::Network(e.to_string())
                }
            })?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let parsed: GqlResponse<T> = match serde_json::from_str(&text) {
            Ok(p) => p,
            Err(_) => {
                if status.as_u16() == 429 {
                    return Err(ProviderError::Api {
                        status: 429,
                        message: "límite de peticiones de AniList alcanzado".into(),
                    });
                }
                return Err(ProviderError::Parse(format!(
                    "respuesta GraphQL inválida (HTTP {})",
                    status.as_u16()
                )));
            }
        };
        if let Some(errors) = &parsed.errors {
            let not_found = errors.iter().any(|e| {
                e.status == Some(404)
                    || e.message.to_lowercase().contains("not found")
                    || e.message.to_lowercase().contains("no found")
            });
            if not_found {
                return Ok(None);
            }
            if let Some(first) = errors.first() {
                return Err(ProviderError::Api {
                    status: first.status.unwrap_or(status.as_u16()),
                    message: first.message.clone(),
                });
            }
        }
        Ok(parsed.data)
    }

    /// Consulta `Media(idMal)` y lo convierte al modelo `AniMeta` (sin validar todavía).
    pub async fn fetch_by_mal(&self, mal_id: i64) -> PResult<Option<AniMeta>> {
        let data: Option<MediaData> = self
            .post_graphql(MEDIA_QUERY, serde_json::json!({ "idMal": mal_id }))
            .await?;
        let Some(media) = data.and_then(|d| d.media) else {
            return Ok(None);
        };
        if media.is_adult {
            return Ok(None);
        }
        let title = media.title.unwrap_or_default();
        let cover = media.cover_image.unwrap_or_default();
        let studios = media
            .studios
            .unwrap_or_default()
            .nodes
            .into_iter()
            .map(|s| s.name)
            .filter(|n| !n.is_empty())
            .collect();
        let relations = media
            .relations
            .unwrap_or_default()
            .edges
            .into_iter()
            .filter_map(|e| {
                let node = e.node?;
                let t = node.title.unwrap_or_default();
                let title = t
                    .romaji
                    .filter(|s| !s.is_empty())
                    .or_else(|| t.english.filter(|s| !s.is_empty()))?;
                let node_cover = node.cover_image.unwrap_or_default();
                Some(AniRelation {
                    relation: e.relation_type,
                    title,
                    format: node.format,
                    year: node.season_year,
                    mal_id: node.id_mal,
                    anilist_id: node.id,
                    cover: non_empty(node_cover.large.or(node_cover.extra_large)),
                    is_anime: node.kind.as_deref() == Some("ANIME"),
                })
            })
            .collect();
        Ok(Some(AniMeta {
            anilist_id: media.id,
            mal_id: media.id_mal.or(Some(mal_id)),
            title_romaji: non_empty(title.romaji),
            title_english: non_empty(title.english),
            title_native: non_empty(title.native),
            synonyms: media
                .synonyms
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            banner: non_empty(media.banner_image),
            cover: non_empty(cover.extra_large.or(cover.large)),
            description: non_empty(media.description),
            genres: media.genres,
            score: media.average_score,
            year: media.season_year,
            status: media.status,
            episodes: media.episodes,
            duration: media.duration,
            format: media.format,
            studios,
            relations,
        }))
    }
}

#[async_trait]
impl MetadataProvider for AniListProvider {
    async fn metadata_for(&self, detail: &AnimeDetail) -> PResult<Option<AniMeta>> {
        let Some(mal_id) = detail.mal_id else {
            return Ok(None);
        };
        let Some(meta) = self.fetch_by_mal(mal_id).await? else {
            return Ok(None);
        };
        if validate_meta(detail, &meta).is_some() {
            Ok(Some(meta))
        } else {
            tracing::info!(
                slug = %detail.slug,
                mal_id,
                "metadatos de AniList rechazados por validación; se conservan los datos de AnimeAV1"
            );
            Ok(None)
        }
    }

    async fn metadata_by_title(&self, detail: &AnimeDetail) -> PResult<Option<AniMeta>> {
        let mut queries: Vec<String> = vec![detail.title.clone()];
        for alt in detail.alternative_titles.iter().take(2) {
            if !alt.trim().is_empty() {
                queries.push(alt.clone());
            }
        }
        let mut valid: Vec<(f32, AniMeta)> = Vec::new();
        for q in queries {
            let hits = match self.search_hits(&q, 5).await {
                Ok(h) => h,
                Err(_) => continue,
            };
            for hit in hits.into_iter().take(3) {
                if valid.iter().any(|(_, m)| m.mal_id == Some(hit.mal_id)) {
                    continue;
                }
                let Ok(Some(meta)) = self.fetch_by_mal(hit.mal_id).await else {
                    continue;
                };
                if let Some(score) = validate_meta(detail, &meta) {
                    valid.push((score, meta));
                }
            }
            if !valid.is_empty() {
                break;
            }
        }
        valid.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        if let Some((best_score, best_meta)) = valid.first().cloned() {
            let second = valid.get(1).map(|(s, _)| *s).unwrap_or(0.0);
            if best_score >= 0.65 && (second == 0.0 || best_score - second >= 0.05) {
                return Ok(Some(best_meta));
            }
        }
        Ok(None)
    }

    async fn search_hits(&self, query: &str, limit: u32) -> PResult<Vec<MetaSearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(vec![]);
        }
        let data: Option<SearchData> = self
            .post_graphql(
                SEARCH_QUERY,
                serde_json::json!({ "search": q, "perPage": limit.clamp(1, 12) }),
            )
            .await?;
        let mut out = Vec::new();
        if let Some(page) = data.and_then(|d| d.page) {
            for m in page.media {
                if let Some(mal_id) = m.id_mal {
                    let t = m.title.unwrap_or_default();
                    out.push(MetaSearchHit {
                        mal_id,
                        romaji: non_empty(t.romaji),
                        english: non_empty(t.english),
                    });
                }
            }
        }
        Ok(out)
    }
}

/// Convierte la respuesta cruda de `Media(idMal)` en `AniMeta` (expuesto para pruebas).
/// Acepta tanto la respuesta GraphQL completa (`{"data":{"Media":...}}`) como `{"Media":...}`.
pub fn parse_media_json(value: &serde_json::Value) -> Option<AniMeta> {
    let root = value.get("data").unwrap_or(value);
    let data: MediaData = serde_json::from_value(root.clone()).ok()?;
    let media = data.media?;
    let title = media.title.unwrap_or_default();
    let cover = media.cover_image.unwrap_or_default();
    Some(AniMeta {
        anilist_id: media.id,
        mal_id: media.id_mal,
        title_romaji: non_empty(title.romaji),
        title_english: non_empty(title.english),
        title_native: non_empty(title.native),
        synonyms: media.synonyms,
        banner: non_empty(media.banner_image),
        cover: non_empty(cover.extra_large.or(cover.large)),
        description: non_empty(media.description),
        genres: media.genres,
        score: media.average_score,
        year: media.season_year,
        status: media.status,
        episodes: media.episodes,
        duration: media.duration,
        format: media.format,
        studios: vec![],
        relations: vec![],
    })
}

/// Estados de AniList traducidos para la interfaz (solo etiquetas, no se inventan datos).
pub fn status_label_es(anilist_status: &str) -> Option<&'static str> {
    match anilist_status.to_ascii_uppercase().as_str() {
        "FINISHED" => Some("Finalizado"),
        "RELEASING" => Some("En emisión"),
        "NOT_YET_RELEASED" => Some("Próximamente"),
        "HIATUS" => Some("En pausa"),
        "CANCELLED" => Some("Cancelado"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_respuesta_real_de_anilist() {
        let raw: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/anilist_naruto.json")).unwrap();
        let meta = parse_media_json(&raw).expect("respuesta válida");
        assert_eq!(meta.anilist_id, 20);
        assert_eq!(meta.mal_id, Some(20));
        assert_eq!(meta.year, Some(2002));
        assert_eq!(meta.episodes, Some(220));
        assert_eq!(meta.format.as_deref(), Some("TV"));
        assert!(meta.banner.as_deref().unwrap_or("").contains("anilistcdn"));
        assert!(meta.description.as_deref().unwrap_or("").contains("Naruto"));
    }

    #[test]
    fn traduce_estados() {
        assert_eq!(status_label_es("RELEASING"), Some("En emisión"));
        assert_eq!(status_label_es("FINISHED"), Some("Finalizado"));
        assert_eq!(status_label_es("???"), None);
    }
}
