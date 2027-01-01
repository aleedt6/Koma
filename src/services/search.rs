//! Asociación de metadatos y utilidades de búsqueda.
//!
//! Reglas (ver AGENTS.md): el identificador estable (`malId`) es la base, pero toda
//! asociación se valida con título normalizado / títulos alternativos, año, formato y
//! número de episodios. Ante ambigüedad se conservan solo los datos del proveedor
//! principal. Nunca se mezclan temporadas, películas, especiales ni remakes.

use crate::models::{normalize_title, AniMeta, AnimeDetail, CatalogItem};
use std::collections::BTreeSet;

pub fn title_tokens(raw: &str) -> BTreeSet<String> {
    normalize_title(raw)
        .split_whitespace()
        .map(|s| s.to_string())
        .collect()
}

/// Similitud [0, 1] entre dos títulos: igualdad normalizada, contención de tokens o Jaccard.
pub fn title_similarity(a: &str, b: &str) -> f32 {
    let na = normalize_title(a);
    let nb = normalize_title(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let ta = title_tokens(&na);
    let tb = title_tokens(&nb);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f32;
    let union = ta.union(&tb).count() as f32;
    let jaccard = inter / union;
    let subset = if inter == ta.len() as f32 || inter == tb.len() as f32 {
        let small = ta.len().min(tb.len()) as f32;
        let large = ta.len().max(tb.len()) as f32;
        0.55 + 0.35 * (small / large)
    } else {
        0.0
    };
    let compact_a: String = na.chars().filter(|c| !c.is_whitespace()).collect();
    let compact_b: String = nb.chars().filter(|c| !c.is_whitespace()).collect();
    let compact = if compact_a == compact_b {
        0.98
    } else if compact_a.contains(&compact_b) || compact_b.contains(&compact_a) {
        0.7 + 0.2
            * (compact_a.len().min(compact_b.len()) as f32
                / compact_a.len().max(compact_b.len()) as f32)
    } else {
        0.0
    };
    jaccard.max(subset).max(compact).clamp(0.0, 1.0)
}

fn format_matches(kind: &str, format: Option<&str>) -> Option<bool> {
    let format = format?.to_ascii_uppercase();
    let k = normalize_title(kind);
    if k.is_empty() {
        return None;
    }
    let expected: &[&str] = if k.contains("tv") {
        &["TV", "TV_SHORT"]
    } else if k.contains("pelicula") || k.contains("movie") || k.contains("film") {
        &["MOVIE"]
    } else if k.contains("ova") {
        &["OVA"]
    } else if k.contains("ona") {
        &["ONA"]
    } else if k.contains("especial") || k.contains("special") {
        &["SPECIAL", "TV_SPECIAL"]
    } else {
        return None;
    };
    Some(expected.contains(&format.as_str()))
}

fn is_movie_kind(kind: &str) -> bool {
    let k = normalize_title(kind);
    k.contains("pelicula") || k.contains("movie") || k.contains("film")
}

/// Valida la asociación entre la ficha de AnimeAV1 y los metadatos de AniList.
/// Devuelve la confianza [0, 1] si la asociación es aceptable.
pub fn validate_meta(detail: &AnimeDetail, meta: &AniMeta) -> Option<f32> {
    // El identificador de AniList debe corresponder al malId consultado.
    if let (Some(expected), Some(got)) = (detail.mal_id, meta.mal_id) {
        if expected != got {
            return None;
        }
    }

    let mut provider_titles = vec![detail.title.clone()];
    provider_titles.extend(detail.alternative_titles.iter().cloned());
    let mut meta_titles: Vec<&str> = Vec::new();
    if let Some(t) = &meta.title_romaji {
        meta_titles.push(t);
    }
    if let Some(t) = &meta.title_english {
        meta_titles.push(t);
    }
    if let Some(t) = &meta.title_native {
        meta_titles.push(t);
    }
    meta_titles.extend(meta.synonyms.iter().map(String::as_str));

    let title_score = provider_titles
        .iter()
        .flat_map(|pt| meta_titles.iter().map(move |mt| title_similarity(pt, mt)))
        .fold(0.0f32, f32::max);

    if title_score < 0.45 {
        return None;
    }

    // Año: una diferencia de más de un año indica remake, temporada distinta u otra obra.
    let year_score = match (detail.year, meta.year) {
        (Some(a), Some(b)) => {
            let diff = (a - b).abs();
            if diff > 1 {
                return None;
            }
            if diff == 0 {
                1.0
            } else {
                0.6
            }
        }
        _ => 0.5,
    };

    // Formato: película contra serie (o viceversa) siempre se rechaza.
    let format_check = format_matches(&detail.kind, meta.format.as_deref());
    if let Some(false) = format_check {
        let meta_is_movie = meta
            .format
            .as_deref()
            .map(|f| f.eq_ignore_ascii_case("MOVIE"))
            .unwrap_or(false);
        if is_movie_kind(&detail.kind) || meta_is_movie {
            return None;
        }
    }
    let format_score = match format_check {
        Some(true) => 1.0,
        Some(false) => 0.25,
        None => 0.5,
    };

    let episodes_score = match (detail.episodes.len() as i32, meta.episodes) {
        (a, Some(b)) if a > 0 && b > 0 => {
            let diff = (a - b).abs();
            if diff == 0 {
                1.0
            } else if diff <= 1 {
                0.65
            } else {
                0.2
            }
        }
        _ => 0.5,
    };

    // Títulos casi idénticos con año y formato compatibles compensan diferencias de conteo.
    let score =
        0.58 * title_score + 0.18 * year_score + 0.12 * episodes_score + 0.12 * format_score;
    let exact_title = (title_score - 1.0).abs() < f32::EPSILON;
    let threshold = if exact_title && year_score >= 0.99 {
        0.62
    } else {
        0.70
    };
    if score >= threshold {
        Some(score)
    } else {
        None
    }
}

/// Une resultados de búsqueda de varias fuentes sin duplicados (clave: slug / id).
pub fn merge_unique(primary: Vec<CatalogItem>, extras: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut out: Vec<CatalogItem> = Vec::new();
    let mut seen_slugs = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    for item in primary.into_iter().chain(extras) {
        if seen_slugs.contains(&item.slug) || seen_ids.contains(&item.id) {
            continue;
        }
        seen_slugs.insert(item.slug.clone());
        seen_ids.insert(item.id);
        out.push(item);
    }
    out
}

/// Construye un elemento de catálogo a partir de una ficha (para resultados enlazados).
pub fn catalog_item_from_detail(d: &AnimeDetail) -> CatalogItem {
    CatalogItem {
        id: d.id,
        title: d.title.clone(),
        cover: d.cover.clone(),
        synopsis: d.synopsis.clone(),
        slug: d.slug.clone(),
        kind: d.kind.clone(),
        url: d.url.clone(),
    }
}

/// Búsqueda con títulos alternativos:
/// 1. Consulta el proveedor principal (AnimeAV1) por el texto tal cual.
/// 2. Si hay pocos resultados, consulta AniList por romaji/inglés, enlaza cada `malId`
///    con el catálogo de AnimeAV1 (usando enlaces ya conocidos o buscando por título y
///    verificando `malId` en la ficha) y añade las obras encontradas sin duplicarlas.
///
/// El número de fichas extra a verificar está acotado para no bloquear la búsqueda.
pub async fn search_with_alternate_titles(
    providers: &crate::providers::ProviderHub,
    db: &crate::database::Database,
    text: &str,
) -> crate::core::errors::PResult<crate::core::events::SearchOutcome> {
    use crate::core::events::{ProviderLink, SearchOutcome};
    use crate::models::SearchPage;
    use crate::providers::CatalogQuery;

    let trimmed = text.trim();
    let query = CatalogQuery {
        search: trimmed.to_string(),
        order: "default".into(),
        page: 1,
        ..Default::default()
    };
    let primary = providers.catalog.catalog_page(&query).await?;
    let mut links: Vec<ProviderLink> = Vec::new();
    if trimmed.is_empty() || primary.media.len() >= 8 {
        return Ok(SearchOutcome {
            page: primary,
            links,
        });
    }
    let hits = match providers.metadata.search_hits(trimmed, 6).await {
        Ok(h) => h,
        Err(_) => {
            return Ok(SearchOutcome {
                page: primary,
                links,
            })
        }
    };
    let mal_ids: Vec<i64> = hits.iter().map(|h| h.mal_id).collect();
    let known = db.links_by_mal(&mal_ids);
    let mut extras: Vec<CatalogItem> = Vec::new();
    let mut detail_budget: usize = 4;
    let mut seen_slugs: std::collections::BTreeSet<String> =
        primary.media.iter().map(|m| m.slug.clone()).collect();

    for hit in &hits {
        if detail_budget == 0 {
            break;
        }
        // 1) Enlace ya conocido por búsquedas/fichas anteriores.
        if let Some(slug) = known.get(&hit.mal_id) {
            if seen_slugs.contains(slug) {
                continue;
            }
            detail_budget = detail_budget.saturating_sub(1);
            if let Ok(detail) = providers.episodes.detail(slug).await {
                if detail.mal_id == Some(hit.mal_id) {
                    seen_slugs.insert(detail.slug.clone());
                    extras.push(catalog_item_from_detail(&detail));
                }
            }
            continue;
        }
        // 2) Buscar por los títulos que AniList conoce (romaji / inglés) en AnimeAV1.
        let titles: Vec<&str> = [hit.romaji.as_deref(), hit.english.as_deref()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        'titles: for title in titles {
            if detail_budget == 0 {
                break;
            }
            let Ok(res) = providers.catalog.search(title, 1).await else {
                continue;
            };
            for cand in res.media.iter().take(2) {
                if seen_slugs.contains(&cand.slug) || detail_budget == 0 {
                    continue;
                }
                detail_budget = detail_budget.saturating_sub(1);
                if let Ok(detail) = providers.episodes.detail(&cand.slug).await {
                    if detail.mal_id == Some(hit.mal_id) {
                        seen_slugs.insert(detail.slug.clone());
                        let _ =
                            db.link_put(hit.mal_id, &detail.slug, Some(detail.id), &detail.title);
                        links.push(ProviderLink {
                            mal_id: hit.mal_id,
                            slug: detail.slug.clone(),
                            anime_id: Some(detail.id),
                            title: detail.title.clone(),
                        });
                        extras.push(catalog_item_from_detail(&detail));
                        break 'titles;
                    }
                }
            }
        }
    }

    let media = merge_unique(primary.media.clone(), extras);
    if media.len() == primary.media.len() {
        return Ok(SearchOutcome {
            page: primary,
            links,
        });
    }
    let added = (media.len() - primary.media.len()) as u32;
    Ok(SearchOutcome {
        page: SearchPage {
            media,
            total_results: primary.total_results + added,
            total_pages: primary.total_pages.max(1),
            current_page: 1,
            ..primary
        },
        links,
    })
}

/// Fusiona el resultado nativo con los resultados externos. Si AnimeAV1 falla pero hay
/// resultados de otros proveedores, la búsqueda sigue funcionando; los duplicados por
/// título normalizado se eliminan conservando primero el resultado nativo.
pub fn merge_search_results(
    native: crate::core::errors::PResult<crate::core::events::SearchOutcome>,
    addon: Vec<CatalogItem>,
) -> crate::core::errors::PResult<crate::core::events::SearchOutcome> {
    use crate::core::events::SearchOutcome;
    use crate::models::SearchPage;
    use crate::providers::stremio;

    match native {
        Ok(outcome) => {
            let native_media = outcome.page.media;
            let native_total = outcome.page.total_results;
            let media = stremio::merge_catalog_items(vec![native_media, addon]);
            let total_results = native_total.max(media.len() as u32);
            let page = SearchPage {
                media,
                total_results,
                ..outcome.page
            };
            Ok(SearchOutcome {
                page,
                links: outcome.links,
            })
        }
        Err(err) => {
            if addon.is_empty() {
                return Err(err);
            }
            let total_results = addon.len() as u32;
            Ok(SearchOutcome {
                page: SearchPage {
                    current_page: 1,
                    has_next_page: false,
                    previous_page: None,
                    next_page: None,
                    total_pages: 1,
                    total_results,
                    media: addon,
                },
                links: Vec::new(),
            })
        }
    }
}

/// Búsqueda unificada: AnimeAV1 (con títulos alternativos) y proveedores externos del
/// addon se consultan en paralelo; se fusionan sin duplicados y sin descartar resultados
/// si uno de los proveedores falla.
pub async fn search_unified(
    providers: &crate::providers::ProviderHub,
    db: &crate::database::Database,
    text: &str,
) -> crate::core::errors::PResult<crate::core::events::SearchOutcome> {
    let (native, addon) = tokio::join!(
        search_with_alternate_titles(providers, db, text),
        crate::services::aggregator::search_all(&providers.stremio, db, text)
    );
    merge_search_results(native, addon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AniMeta, AnimeDetail};

    fn detail(title: &str, kind: &str, year: Option<i32>, eps: i32, mal: i64) -> AnimeDetail {
        AnimeDetail {
            id: 1,
            title: title.into(),
            slug: "x".into(),
            alternative_titles: vec![],
            status: "Finalizado".into(),
            rating: None,
            kind: kind.into(),
            cover: String::new(),
            synopsis: String::new(),
            genres: vec![],
            year,
            start_date: None,
            end_date: None,
            mal_id: Some(mal),
            mature: false,
            votes: None,
            episodes: (1..=eps)
                .map(|n| crate::models::EpisodeRef {
                    number: n,
                    slug: format!("x-{n}"),
                    thumbnail: String::new(),
                    url: String::new(),
                    title: None,
                })
                .collect(),
            url: String::new(),
            related: vec![],
            next_airing_episode: None,
        }
    }

    fn meta(romaji: &str, english: &str, format: &str, year: i32, eps: i32, mal: i64) -> AniMeta {
        AniMeta {
            anilist_id: 1,
            mal_id: Some(mal),
            title_romaji: Some(romaji.into()),
            title_english: Some(english.into()),
            title_native: None,
            synonyms: vec![],
            banner: None,
            cover: None,
            description: None,
            genres: vec![],
            score: None,
            year: Some(year),
            status: None,
            episodes: Some(eps),
            duration: None,
            format: Some(format.into()),
            studios: vec![],
            relations: vec![],
        }
    }

    #[test]
    fn similitud_de_titulos() {
        assert_eq!(title_similarity("Naruto", "NARUTO"), 1.0);
        assert!(title_similarity("Shingeki no Kyojin", "Shingeki no Kyojin Season 2") > 0.5);
        assert!(title_similarity("Shingeki no Kyojin", "Shingeki no Kyojin Season 2") < 0.9);
        assert!(title_similarity("Naruto", "Bleach") < 0.2);
    }

    #[test]
    fn acepta_coincidencia_correcta() {
        let d = detail("Naruto", "TV Anime", Some(2002), 220, 20);
        let m = meta("NARUTO", "Naruto", "TV", 2002, 220, 20);
        let score = validate_meta(&d, &m).expect("debe aceptar");
        assert!(score > 0.95, "score={score}");
    }

    #[test]
    fn rechaza_remake_con_otro_ano() {
        let d = detail("Fruits Basket", "TV Anime", Some(2001), 26, 120);
        let m = meta("Fruits Basket (2019)", "Fruits Basket", "TV", 2019, 25, 120);
        // Mismo malId pero año muy distinto: asociación ambigua, se conserva el proveedor.
        assert!(validate_meta(&d, &m).is_none());
    }

    #[test]
    fn rechaza_pelicula_contra_serie() {
        let d = detail("Naruto", "TV Anime", Some(2002), 220, 20);
        let m = meta("NARUTO", "Naruto", "MOVIE", 2002, 1, 20);
        assert!(validate_meta(&d, &m).is_none());
    }

    #[test]
    fn rechaza_titulos_distintos() {
        let d = detail("Bleach", "TV Anime", Some(2004), 366, 269);
        let m = meta("NARUTO", "Naruto", "TV", 2004, 366, 269);
        assert!(validate_meta(&d, &m).is_none());
    }

    #[test]
    fn rechaza_mal_id_distinto() {
        let d = detail("Naruto", "TV Anime", Some(2002), 220, 20);
        let m = meta("NARUTO", "Naruto", "TV", 2002, 220, 21);
        assert!(validate_meta(&d, &m).is_none());
    }

    #[test]
    fn fusiona_resultados_sin_duplicados() {
        let mk = |id: i64, slug: &str| CatalogItem {
            id,
            title: slug.into(),
            cover: String::new(),
            synopsis: String::new(),
            slug: slug.into(),
            kind: "TV Anime".into(),
            url: String::new(),
        };
        let merged = merge_unique(
            vec![mk(1, "a"), mk(2, "b")],
            vec![mk(2, "b"), mk(3, "c"), mk(4, "c")],
        );
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[2].slug, "c");
    }

    #[test]
    fn busqueda_unificada_fusiona_duplicados_y_tolera_fallo_nativo() {
        use crate::core::errors::ProviderError;
        use crate::core::events::SearchOutcome;
        use crate::models::SearchPage;
        let item = |id: i64, slug: &str, title: &str| CatalogItem {
            id,
            title: title.into(),
            cover: String::new(),
            synopsis: String::new(),
            slug: slug.into(),
            kind: "TV Anime".into(),
            url: String::new(),
        };
        let native = Ok(SearchOutcome {
            page: SearchPage {
                current_page: 1,
                has_next_page: true,
                total_pages: 2,
                total_results: 1,
                media: vec![item(1, "sousou-no-frieren", "Sousou no Frieren")],
                ..Default::default()
            },
            links: vec![],
        });
        let merged = merge_search_results(
            native,
            vec![
                item(2, "tioanime:sousou-no-frieren", "Sousou no Frieren"),
                item(3, "latanime:grotesqqque", "GROTESQQQUE Latino"),
            ],
        )
        .unwrap();
        assert_eq!(merged.page.media.len(), 2);
        assert_eq!(merged.page.media[0].slug, "sousou-no-frieren");
        assert_eq!(merged.page.media[1].slug, "latanime:grotesqqque");
        assert!(merged.page.has_next_page);

        // AnimeAV1 caído: los proveedores externos mantienen el catálogo operativo.
        let fallback = merge_search_results(
            Err(ProviderError::Network("sin red".into())),
            vec![item(4, "tioanime:spirit-circle", "Spirit Circle")],
        )
        .unwrap();
        assert_eq!(fallback.page.media.len(), 1);
        assert_eq!(fallback.page.media[0].slug, "tioanime:spirit-circle");

        // Todos los proveedores caídos: se propaga el error nativo.
        assert!(
            merge_search_results(Err(ProviderError::Network("sin red".into())), vec![]).is_err()
        );
    }
}
