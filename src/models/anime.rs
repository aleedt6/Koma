//! Modelos de dominio del catálogo, la ficha y los metadatos complementarios.

use serde::{Deserialize, Deserializer, Serialize};

/// Elemento de listado tal y como lo devuelve la API de AnimeAV1.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogItem {
    pub id: i64,
    pub title: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub synopsis: String,
    pub slug: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    #[serde(default)]
    pub current_page: u32,
    #[serde(default)]
    pub has_next_page: bool,
    #[serde(default)]
    pub previous_page: Option<String>,
    #[serde(default)]
    pub next_page: Option<String>,
    #[serde(default)]
    pub total_pages: u32,
    #[serde(default)]
    pub total_results: u32,
    #[serde(default)]
    pub media: Vec<CatalogItem>,
}

/// Episodio disponible en el proveedor principal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeRef {
    pub number: i32,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub url: String,
    /// Título propio del episodio si el proveedor lo aporta (no se inventa).
    #[serde(default)]
    pub title: Option<String>,
}

/// Anime relacionado (secuelas, precuelas, películas, OVAs...).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RelatedAnime {
    pub title: String,
    #[serde(default)]
    pub relation: String,
    pub slug: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default, deserialize_with = "de_opt_i32")]
    pub year: Option<i32>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub url: String,
}

impl RelatedAnime {
    /// Solo secuelas y precuelas se consideran temporadas de la misma serie.
    /// Películas, OVAs, resúmenes y versiones alternativas nunca se mezclan.
    pub fn is_season(&self) -> bool {
        let r = self.relation.to_lowercase();
        r.contains("secuela") || r.contains("precuela")
    }
}

/// Ficha completa devuelta por `GET /anime/{slug}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnimeDetail {
    pub id: i64,
    pub title: String,
    pub slug: String,
    #[serde(default)]
    pub alternative_titles: Vec<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default, deserialize_with = "de_opt_f64")]
    pub rating: Option<f64>,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub synopsis: String,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default, deserialize_with = "de_opt_i32")]
    pub year: Option<i32>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default, rename = "malId", deserialize_with = "de_opt_i64")]
    pub mal_id: Option<i64>,
    #[serde(default)]
    pub mature: bool,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub votes: Option<i64>,
    #[serde(default)]
    pub episodes: Vec<EpisodeRef>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub related: Vec<RelatedAnime>,
    #[serde(default)]
    pub next_airing_episode: Option<serde_json::Value>,
}

impl AnimeDetail {
    pub fn episode(&self, number: i32) -> Option<&EpisodeRef> {
        self.episodes.iter().find(|e| e.number == number)
    }

    pub fn max_episode(&self) -> Option<i32> {
        self.episodes.iter().map(|e| e.number).max()
    }

    /// Episodios ordenados por número (algunos proveedores los devuelven desordenados).
    pub fn sorted_episodes(&self) -> Vec<EpisodeRef> {
        let mut eps = self.episodes.clone();
        eps.sort_by_key(|e| e.number);
        eps
    }

    /// Temporadas navegables: la actual + secuelas/precuelas directas.
    pub fn seasons(&self) -> Vec<SeasonLink> {
        let mut out = vec![SeasonLink {
            title: self.title.clone(),
            slug: self.slug.clone(),
            cover: self.cover.clone(),
            year: self.year,
            relation: None,
        }];
        for r in self.related.iter().filter(|r| r.is_season()) {
            if r.slug == self.slug || out.iter().any(|s| s.slug == r.slug) {
                continue;
            }
            out.push(SeasonLink {
                title: r.title.clone(),
                slug: r.slug.clone(),
                cover: r.cover.clone(),
                year: r.year,
                relation: Some(r.relation.clone()),
            });
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeasonLink {
    pub title: String,
    pub slug: String,
    pub cover: String,
    pub year: Option<i32>,
    pub relation: Option<String>,
}

/// Metadatos complementarios obtenidos de AniList y validados contra AnimeAV1.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct AniMeta {
    #[serde(default)]
    pub anilist_id: i64,
    #[serde(default)]
    pub mal_id: Option<i64>,
    #[serde(default)]
    pub title_romaji: Option<String>,
    #[serde(default)]
    pub title_english: Option<String>,
    #[serde(default)]
    pub title_native: Option<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub score: Option<i32>,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub episodes: Option<i32>,
    #[serde(default)]
    pub duration: Option<i32>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub studios: Vec<String>,
    #[serde(default)]
    pub relations: Vec<AniRelation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct AniRelation {
    pub relation: String,
    pub title: String,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub mal_id: Option<i64>,
    #[serde(default)]
    pub anilist_id: i64,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub is_anime: bool,
}

/// Ficha enriquecida que consume la interfaz.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetailBundle {
    pub detail: AnimeDetail,
    #[serde(default)]
    pub meta: Option<AniMeta>,
}

impl DetailBundle {
    /// URL panorámica real (AniList) si existe y la asociación fue validada.
    pub fn banner_url(&self) -> Option<&str> {
        self.meta
            .as_ref()
            .and_then(|m| m.banner.as_deref())
            .filter(|s| !s.is_empty())
    }

    /// Portada de mayor resolución disponible.
    pub fn best_cover(&self) -> &str {
        self.meta
            .as_ref()
            .and_then(|m| m.cover.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.detail.cover)
    }

    pub fn alt_titles(&self) -> Vec<String> {
        let mut out = Vec::new();
        let main = normalize_title(&self.detail.title);
        if let Some(meta) = &self.meta {
            for candidate in [
                meta.title_romaji.as_deref(),
                meta.title_english.as_deref(),
                meta.title_native.as_deref(),
            ]
            .into_iter()
            .flatten()
            .chain(meta.synonyms.iter().map(String::as_str))
            {
                push_alt_title(&mut out, candidate, &main);
            }
        }
        for alt in &self.detail.alternative_titles {
            push_alt_title(&mut out, alt, &main);
        }
        out
    }
}

/// Añade un título alternativo sin duplicar (la interfaz incluye fallback Noto Sans JP,
/// por lo que los títulos nativos en japonés se muestran correctamente).
fn push_alt_title(out: &mut Vec<String>, candidate: &str, main_norm: &str) {
    let c = candidate.trim();
    if c.is_empty() || normalize_title(c) == main_norm {
        return;
    }
    if !out
        .iter()
        .any(|t: &String| normalize_title(t) == normalize_title(c))
    {
        out.push(c.to_string());
    }
}

/// Último episodio publicado, ya normalizado con el slug del anime.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeRelease {
    pub anime_title: String,
    pub anime_slug: String,
    pub number: i32,
    pub episode_slug: String,
    pub cover: String,
    pub url: String,
}

impl EpisodeRelease {
    /// Miniatura horizontal real del episodio en el CDN de AnimeAV1.
    pub fn thumbnail_url(&self) -> String {
        self.cover.clone()
    }
}

pub fn normalize_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let mapped = match lower {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            'の' => ' ',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if mapped == ' ' {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(mapped);
            last_space = false;
        }
    }
    out.trim().to_string()
}

/// Convierte números o cadenas numéricas en `Option<i64>`; `null`/vacío → `None`.
pub fn de_opt_i64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    })
}

pub fn de_opt_i32<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i32>, D::Error> {
    Ok(de_opt_i64(d)?.map(|v| v as i32))
}

pub fn de_opt_f64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_titulos() {
        assert_eq!(
            normalize_title("Shingeki no Kyojin: Season 2"),
            "shingeki no kyojin season 2"
        );
        assert_eq!(normalize_title("  ¡Naruto!  "), "naruto");
        assert_eq!(normalize_title("Pokémon"), "pokemon");
        assert_eq!(normalize_title("Fate/stay night"), "fate stay night");
    }

    #[test]
    fn solo_secuelas_y_precuelas_son_temporadas() {
        let mk = |rel: &str| RelatedAnime {
            title: "x".into(),
            relation: rel.into(),
            slug: "x".into(),
            cover: String::new(),
            year: None,
            start_date: None,
            url: String::new(),
        };
        assert!(mk("Secuela").is_season());
        assert!(mk("Precuela").is_season());
        assert!(!mk("Otro").is_season());
        assert!(!mk("Versión Alternativa").is_season());
        assert!(!mk("Resumen").is_season());
    }

    #[test]
    fn seasons_incluye_actual_y_filtra_peliculas() {
        let detail: AnimeDetail = serde_json::from_str(
            r#"{"id":1,"title":"A","slug":"a","related":[
                {"title":"A Movie","relation":"Otro","slug":"a-movie"},
                {"title":"A Season 2","relation":"Secuela","slug":"a-2","year":2024}
            ]}"#,
        )
        .unwrap();
        let s = detail.seasons();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].slug, "a");
        assert_eq!(s[1].slug, "a-2");
        assert_eq!(s[1].relation.as_deref(), Some("Secuela"));
    }
}
