//! Construcción de la pantalla de Inicio con datos reales del proveedor.
//!
//! - Héroe: primer anime destacado de "En emisión" con ficha + metadatos validados.
//! - "Últimos episodios": `GET /list/latest-episodes` (un episodio por anime).
//! - "En emisión", "Populares" y "Mejor valorados": catálogo real filtrado/ordenado.
//! - Se eliminan duplicados entre filas para no repetir el mismo anime innecesariamente.

use crate::core::errors::{PResult, ProviderError};
use crate::database::Database;
use crate::models::{CatalogItem, DetailBundle, EpisodeRelease};
use crate::providers::stremio::catalog_dedupe_key;
use crate::providers::{CatalogQuery, ProviderHub};
use crate::services::aggregator;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowKind {
    Airing,
    Popular,
    TopRated,
}

impl RowKind {
    pub fn title(self) -> &'static str {
        match self {
            RowKind::Airing => "En emisión",
            RowKind::Popular => "Populares",
            RowKind::TopRated => "Mejor valorados",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeRow {
    pub kind: RowKind,
    pub items: Vec<CatalogItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HomeData {
    pub hero: Option<DetailBundle>,
    pub latest: Vec<EpisodeRelease>,
    pub rows: Vec<HomeRow>,
}

fn dedupe_catalog(
    lists: &[Vec<CatalogItem>],
    seen: &BTreeSet<String>,
    limit: usize,
) -> Vec<CatalogItem> {
    let mut out = Vec::new();
    let mut local = BTreeSet::new();
    for list in lists {
        for item in list {
            if seen.contains(&item.slug) || local.contains(&item.slug) || item.slug.is_empty() {
                continue;
            }
            local.insert(item.slug.clone());
            out.push(item.clone());
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

fn dedupe_latest(
    latest: Vec<EpisodeRelease>,
    seen: &BTreeSet<String>,
    limit: usize,
) -> Vec<EpisodeRelease> {
    let mut out = Vec::new();
    let mut local = BTreeSet::new();
    for item in latest {
        if seen.contains(&item.anime_slug) || local.contains(&item.anime_slug) {
            continue;
        }
        local.insert(item.anime_slug.clone());
        out.push(item);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Construye las filas del inicio a partir de respuestas ya obtenidas (función pura, testeable).
pub fn build_rows(
    hero_slug: Option<&str>,
    latest: Vec<EpisodeRelease>,
    airing_candidates: Vec<Vec<CatalogItem>>,
    popular_candidates: Vec<Vec<CatalogItem>>,
    top_candidates: Vec<Vec<CatalogItem>>,
) -> (Vec<EpisodeRelease>, Vec<HomeRow>) {
    let mut seen = BTreeSet::new();
    if let Some(slug) = hero_slug {
        seen.insert(slug.to_string());
    }
    let latest_clean = dedupe_latest(latest, &seen, 18);
    let mut rows = Vec::new();

    let airing = dedupe_catalog(&airing_candidates, &seen, 18);
    for item in &airing {
        seen.insert(item.slug.clone());
    }
    if !airing.is_empty() {
        rows.push(HomeRow {
            kind: RowKind::Airing,
            items: airing,
        });
    }

    let popular = dedupe_catalog(&popular_candidates, &seen, 18);
    for item in &popular {
        seen.insert(item.slug.clone());
    }
    if !popular.is_empty() {
        rows.push(HomeRow {
            kind: RowKind::Popular,
            items: popular,
        });
    }

    let top = dedupe_catalog(&top_candidates, &seen, 18);
    if !top.is_empty() {
        rows.push(HomeRow {
            kind: RowKind::TopRated,
            items: top,
        });
    }

    (latest_clean, rows)
}

fn query(order: &str, status: &str, page: u32) -> CatalogQuery {
    CatalogQuery {
        status: status.into(),
        order: order.into(),
        page,
        ..Default::default()
    }
}

/// Carga completa de Inicio. Tolera fallos parciales: devuelve lo que haya funcionado.
/// Los proveedores externos aportan animes nuevos a «En emisión» sin duplicar los nativos.
pub async fn load_home(providers: &ProviderHub, db: &Database) -> PResult<HomeData> {
    let q_air_pop_1 = query("popular", "emision", 1);
    let q_air_pop_2 = query("popular", "emision", 2);
    let q_air_score_1 = query("score", "emision", 1);
    let q_air_score_2 = query("score", "emision", 2);
    let q_pop_1 = query("popular", "", 1);
    let q_score_1 = query("score", "", 1);
    let q_score_2 = query("score", "", 2);
    let (latest, airing1, airing2, airing_score1, airing_score2, popular1, top1, top2, addon_air) = tokio::join!(
        providers.catalog.latest_episodes(),
        providers.catalog.catalog_page(&q_air_pop_1),
        providers.catalog.catalog_page(&q_air_pop_2),
        providers.catalog.catalog_page(&q_air_score_1),
        providers.catalog.catalog_page(&q_air_score_2),
        providers.catalog.catalog_page(&q_pop_1),
        providers.catalog.catalog_page(&q_score_1),
        providers.catalog.catalog_page(&q_score_2),
        aggregator::onair_all(&providers.stremio, db),
    );

    let mut issues = Vec::new();
    let mut any_ok = false;

    let latest_vec = match latest {
        Ok(v) => {
            any_ok = true;
            v
        }
        Err(e) => {
            issues.push(format!("Últimos episodios: {e}"));
            vec![]
        }
    };
    let collect = |res: PResult<crate::models::SearchPage>,
                   label: &str,
                   issues: &mut Vec<String>,
                   any_ok: &mut bool|
     -> Vec<CatalogItem> {
        match res {
            Ok(page) => {
                *any_ok = true;
                page.media
            }
            Err(e) => {
                issues.push(format!("{label}: {e}"));
                vec![]
            }
        }
    };
    // El orden de las filas: En emisión (popular + score como respaldo), Populares, Mejor valorados.
    let a1 = collect(airing1, "En emisión", &mut issues, &mut any_ok);
    let a2 = collect(airing2, "En emisión", &mut issues, &mut any_ok);
    let a3 = collect(airing_score1, "En emisión", &mut issues, &mut any_ok);
    let a4 = collect(airing_score2, "En emisión", &mut issues, &mut any_ok);
    let p1 = collect(popular1, "Populares", &mut issues, &mut any_ok);
    let t1 = collect(top1, "Mejor valorados", &mut issues, &mut any_ok);
    let t2 = collect(top2, "Mejor valorados", &mut issues, &mut any_ok);

    if !any_ok {
        return Err(ProviderError::Network(
            "No se pudo cargar el catálogo. Comprueba tu conexión a Internet.".into(),
        ));
    }

    // Héroe: primer anime en emisión con ficha disponible (máximo 3 intentos).
    let mut hero: Option<DetailBundle> = None;
    let mut hero_candidates: Vec<CatalogItem> = Vec::new();
    for list in [&a1, &a2, &a3, &a4] {
        for item in list {
            if !hero_candidates.iter().any(|c| c.slug == item.slug) {
                hero_candidates.push(item.clone());
            }
        }
    }
    for cand in hero_candidates.iter().take(3) {
        match providers.episodes.detail(&cand.slug).await {
            Ok(detail) => {
                let meta = match providers.metadata.metadata_for(&detail).await {
                    Ok(m) => m,
                    Err(e) => {
                        issues.push(format!("Metadatos: {e}"));
                        None
                    }
                };
                hero = Some(DetailBundle { detail, meta });
                break;
            }
            Err(e) => {
                issues.push(format!("Destacado ({}): {e}", cand.title));
            }
        }
    }

    if !issues.is_empty() {
        tracing::debug!("Inicio con avisos parciales: {}", issues.join(" · "));
    }

    // «En emisión»: nativos primero (máx. 12) + animes nuevos de proveedores externos
    // que no existan ya en ninguna fila nativa (hasta completar 18).
    let mut airing_combined: Vec<CatalogItem> = Vec::new();
    let mut seen_titles = std::collections::HashSet::new();
    if let Some(h) = &hero {
        seen_titles.insert(catalog_dedupe_key(&h.detail.title));
    }
    for list in [&a1, &a2, &a3, &a4, &p1, &t1, &t2] {
        for item in list {
            seen_titles.insert(catalog_dedupe_key(&item.title));
        }
    }
    for list in [&a1, &a2, &a3, &a4] {
        for item in list {
            if airing_combined.len() >= 12 {
                break;
            }
            let key = catalog_dedupe_key(&item.title);
            if airing_combined
                .iter()
                .any(|i| i.slug == item.slug || catalog_dedupe_key(&i.title) == key)
            {
                continue;
            }
            airing_combined.push(item.clone());
        }
    }
    for item in addon_air {
        if airing_combined.len() >= 18 {
            break;
        }
        let key = catalog_dedupe_key(&item.title);
        if key.is_empty() || seen_titles.contains(&key) {
            continue;
        }
        if airing_combined
            .iter()
            .any(|i| catalog_dedupe_key(&i.title) == key)
        {
            continue;
        }
        airing_combined.push(item);
    }

    let (latest, rows) = build_rows(
        hero.as_ref().map(|h| h.detail.slug.as_str()),
        latest_vec,
        vec![airing_combined],
        vec![p1],
        vec![t1, t2],
    );

    Ok(HomeData { hero, latest, rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AnimeDetail, EpisodeRef};

    fn item(id: i64, slug: &str) -> CatalogItem {
        CatalogItem {
            id,
            title: slug.to_string(),
            cover: String::new(),
            synopsis: String::new(),
            slug: slug.to_string(),
            kind: "TV Anime".into(),
            url: String::new(),
        }
    }

    fn rel(slug: &str, number: i32) -> EpisodeRelease {
        EpisodeRelease {
            anime_title: slug.to_string(),
            anime_slug: slug.to_string(),
            number,
            episode_slug: format!("{slug}-{number}"),
            cover: String::new(),
            url: String::new(),
        }
    }

    #[test]
    fn filas_sin_duplicados_ni_vacias() {
        let (latest, rows) = build_rows(
            Some("hero"),
            vec![rel("hero", 5), rel("a", 2), rel("a", 1), rel("b", 3)],
            vec![vec![item(1, "hero"), item(2, "c"), item(3, "d")]],
            vec![vec![item(3, "d"), item(4, "e")]],
            vec![vec![]],
        );
        assert_eq!(latest.len(), 2);
        assert!(latest.iter().all(|r| r.anime_slug != "hero"));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, RowKind::Airing);
        assert!(rows[0].items.iter().all(|i| i.slug != "hero"));
        assert!(rows[1].items.iter().all(|i| i.slug != "d"));
        assert!(rows.iter().all(|r| r.kind != RowKind::TopRated)); // fila vacía no se muestra
    }

    #[test]
    fn no_repite_anime_en_filas_posteriores() {
        let (_, rows) = build_rows(
            None,
            vec![],
            vec![vec![item(1, "x"), item(2, "y")]],
            vec![vec![item(1, "x"), item(3, "z")]],
            vec![vec![item(2, "y"), item(3, "z")]],
        );
        let all: Vec<String> = rows
            .iter()
            .flat_map(|r| r.items.iter().map(|i| i.slug.clone()))
            .collect();
        let mut unique = all.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(all.len(), unique.len());
    }

    #[test]
    fn ultimos_episodios_eligen_el_mas_reciente_por_anime() {
        let (latest, _) = build_rows(
            None,
            vec![rel("a", 5), rel("a", 4), rel("b", 1)],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[0].number, 5);
    }

    #[test]
    fn detalle_serializa_con_metadatos() {
        let detail = AnimeDetail {
            id: 1,
            title: "Naruto".into(),
            slug: "naruto".into(),
            alternative_titles: vec![],
            status: "Finalizado".into(),
            rating: Some(8.0),
            kind: "TV Anime".into(),
            cover: "https://cdn/c.jpg".into(),
            synopsis: "s".into(),
            genres: vec!["Acción".into()],
            year: Some(2002),
            start_date: None,
            end_date: None,
            mal_id: Some(20),
            mature: false,
            votes: None,
            episodes: vec![EpisodeRef {
                number: 1,
                slug: "naruto-1".into(),
                thumbnail: String::new(),
                url: String::new(),
                title: None,
            }],
            url: String::new(),
            related: vec![],
            next_airing_episode: None,
        };
        let bundle = DetailBundle { detail, meta: None };
        assert_eq!(bundle.best_cover(), "https://cdn/c.jpg");
        assert!(bundle.banner_url().is_none());
    }
}
