//! Agregador multiproveedor: consulta concurrente de catálogos externos (addon Stremio
//! AnimES), descubrimiento de equivalencias entre proveedores, fusión de episodios y
//! resolución de fuentes directas. Toda la complejidad queda oculta tras el catálogo y la
//! ficha únicos de Koma.

use crate::database::{CacheTable, Database, ProviderEntryRow};
use crate::models::{normalize_title, AnimeDetail, CatalogItem, DetailBundle, Embed};
use crate::providers::stremio::{
    self, ExternalProvider, StremioAddon, StremioMeta, EXTERNAL_PROVIDERS,
};
use crate::providers::ProviderHub;
use crate::services::search::title_similarity;
use serde::de::DeserializeOwned;
use serde::Serialize;

const TTL_SEARCH: i64 = 15 * 60;
const TTL_GENRE: i64 = 30 * 60;
const TTL_ONAIR: i64 = 30 * 60;
const TTL_META: i64 = 24 * 60 * 60;
const MAX_PER_PROVIDER: usize = 15;

fn read_cache<T: DeserializeOwned>(
    db: &Database,
    table: CacheTable,
    key: &str,
    ttl: i64,
) -> Option<T> {
    db.cache_get(table, key, Some(ttl))
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn write_cache<T: Serialize>(db: &Database, table: CacheTable, key: &str, value: &T) {
    if let Ok(json) = serde_json::to_string(value) {
        let _ = db.cache_put(table, key, &json);
    }
}

fn cache_key_scope(prefix: &str, provider: &str, suffix: &str) -> String {
    format!(
        "stremio:{prefix}:{provider}:{}",
        suffix.trim().to_lowercase()
    )
}

async fn search_provider(
    addon: &StremioAddon,
    db: &Database,
    provider: &ExternalProvider,
    query: &str,
) -> Vec<CatalogItem> {
    let key = cache_key_scope("search", provider.key, &normalize_title(query));
    if let Some(items) = read_cache::<Vec<CatalogItem>>(db, CacheTable::Catalog, &key, TTL_SEARCH) {
        return items;
    }
    match addon.search_catalog(provider, query).await {
        Ok(mut items) => {
            items.truncate(MAX_PER_PROVIDER);
            write_cache(db, CacheTable::Catalog, &key, &items);
            items
        }
        Err(e) => {
            tracing::debug!("addon {} búsqueda '{query}' falló: {e}", provider.key);
            Vec::new()
        }
    }
}

async fn genre_provider(
    addon: &StremioAddon,
    db: &Database,
    provider: &ExternalProvider,
    genre: &str,
) -> Vec<CatalogItem> {
    let key = cache_key_scope("genre", provider.key, genre);
    if let Some(items) = read_cache::<Vec<CatalogItem>>(db, CacheTable::Catalog, &key, TTL_GENRE) {
        return items;
    }
    match addon.genre_catalog(provider, genre).await {
        Ok(mut items) => {
            items.truncate(MAX_PER_PROVIDER);
            write_cache(db, CacheTable::Catalog, &key, &items);
            items
        }
        Err(e) => {
            tracing::debug!("addon {} género '{genre}' falló: {e}", provider.key);
            Vec::new()
        }
    }
}

async fn onair_provider(
    addon: &StremioAddon,
    db: &Database,
    provider: &ExternalProvider,
) -> Vec<CatalogItem> {
    let key = cache_key_scope("onair", provider.key, "");
    if let Some(items) = read_cache::<Vec<CatalogItem>>(db, CacheTable::Catalog, &key, TTL_ONAIR) {
        return items;
    }
    match addon.onair_catalog(provider).await {
        Ok(mut items) => {
            items.truncate(MAX_PER_PROVIDER);
            write_cache(db, CacheTable::Catalog, &key, &items);
            items
        }
        Err(e) => {
            tracing::debug!("addon {} en emisión falló: {e}", provider.key);
            Vec::new()
        }
    }
}

/// Búsqueda concurrente en todos los proveedores externos, deduplicada por título.
pub async fn search_all(addon: &StremioAddon, db: &Database, query: &str) -> Vec<CatalogItem> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let (a, b, c, d) = tokio::join!(
        search_provider(addon, db, &EXTERNAL_PROVIDERS[0], query),
        search_provider(addon, db, &EXTERNAL_PROVIDERS[1], query),
        search_provider(addon, db, &EXTERNAL_PROVIDERS[2], query),
        search_provider(addon, db, &EXTERNAL_PROVIDERS[3], query),
    );
    stremio::merge_catalog_items(vec![a, b, c, d])
}

/// Catálogo concurrente por género (solo géneros con slug equivalente en el addon).
pub async fn genre_all(addon: &StremioAddon, db: &Database, genre: &str) -> Vec<CatalogItem> {
    if genre.trim().is_empty() {
        return Vec::new();
    }
    let (a, b, c, d) = tokio::join!(
        genre_provider(addon, db, &EXTERNAL_PROVIDERS[0], genre),
        genre_provider(addon, db, &EXTERNAL_PROVIDERS[1], genre),
        genre_provider(addon, db, &EXTERNAL_PROVIDERS[2], genre),
        genre_provider(addon, db, &EXTERNAL_PROVIDERS[3], genre),
    );
    stremio::merge_catalog_items(vec![a, b, c, d])
}

/// Animes en emisión de todos los proveedores externos (para la fila «En emisión»).
pub async fn onair_all(addon: &StremioAddon, db: &Database) -> Vec<CatalogItem> {
    let (a, b, c, d) = tokio::join!(
        onair_provider(addon, db, &EXTERNAL_PROVIDERS[0]),
        onair_provider(addon, db, &EXTERNAL_PROVIDERS[1]),
        onair_provider(addon, db, &EXTERNAL_PROVIDERS[2]),
        onair_provider(addon, db, &EXTERNAL_PROVIDERS[3]),
    );
    stremio::merge_catalog_items(vec![a, b, c, d])
}

/// Ficha externa con caché de 24 h.
pub async fn provider_meta(
    addon: &StremioAddon,
    db: &Database,
    provider_key: &str,
    provider_id: &str,
) -> Result<StremioMeta, String> {
    let key = format!("stremio:meta:{provider_key}:{provider_id}");
    if let Some(meta) = read_cache::<StremioMeta>(db, CacheTable::Metadata, &key, TTL_META) {
        return Ok(meta);
    }
    let meta = addon
        .meta(provider_key, provider_id)
        .await
        .map_err(|e| e.to_string())?;
    write_cache(db, CacheTable::Metadata, &key, &meta);
    Ok(meta)
}

/// Quita sufijos de idioma del título para buscar en otros proveedores.
pub fn clean_search_title(title: &str) -> String {
    let mut tokens: Vec<&str> = title.split_whitespace().collect();
    while let Some(last) = tokens.last().copied() {
        let low = last
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        if matches!(
            low.as_str(),
            "latino" | "castellano" | "audio" | "dub" | "sub" | "espanol"
        ) {
            tokens.pop();
        } else {
            break;
        }
    }
    tokens.join(" ").trim().to_string()
}

/// Marca de temporada/película/OVA para no fusionar obras distintas.
pub fn season_marker(title: &str) -> Option<String> {
    let norm = normalize_title(&clean_search_title(title));
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).copied().unwrap_or("");
        let prev = i
            .checked_sub(1)
            .and_then(|p| tokens.get(p).copied())
            .unwrap_or("");
        match *tok {
            "movie" | "pelicula" | "film" | "ova" | "oad" | "especial" | "special" | "recap"
            | "resumen" => return Some(tok.to_string()),
            "season" | "temporada" => {
                if !next.is_empty() {
                    return Some(format!("{tok} {next}"));
                }
            }
            "1st" | "2nd" | "3rd" | "4th" | "5th" | "6th" | "7th" | "8th" | "9th" | "final" => {
                if next == "season" {
                    return Some(format!("{tok} season"));
                }
            }
            "part" | "parte" => {
                if !next.is_empty() {
                    return Some(format!("{tok} {next}"));
                }
            }
            _ => {
                if prev.is_empty() && (tok.parse::<i32>().is_ok()) && !next.is_empty() {
                    // «2 temporada» / «2nd» ya cubierto; no inventar marcas.
                }
            }
        }
    }
    None
}

fn candidate_matches_detail(meta: &StremioMeta, base: &AnimeDetail, terms: &[String]) -> bool {
    let base_terms: Vec<String> = terms
        .iter()
        .map(|t| clean_search_title(t))
        .filter(|t| !t.is_empty())
        .collect();
    if base_terms.is_empty() {
        return false;
    }
    // Tipo: una película nunca se mezcla con una serie.
    let cand_kind = stremio::kind_from_stremio(&meta.kind);
    let base_is_movie = normalize_title(&base.kind).contains("pelicula");
    let cand_is_movie = normalize_title(cand_kind).contains("pelicula");
    if cand_is_movie != base_is_movie && !base.kind.is_empty() && !cand_kind.is_empty() {
        return false;
    }
    // Título: mejor similitud entre títulos del candidato y los términos de la ficha base.
    let mut cand_titles = vec![clean_search_title(&meta.name)];
    cand_titles.extend(
        meta.alternative_titles
            .iter()
            .map(|t| clean_search_title(t)),
    );
    let mut best = 0.0f32;
    for ct in &cand_titles {
        for bt in &base_terms {
            best = best.max(title_similarity(ct, bt));
        }
    }
    if best < 0.82 {
        return false;
    }
    // Temporada/OVA/película: la marca debe coincidir.
    let base_marker = season_marker(&base.title);
    let cand_marker = season_marker(&meta.name);
    if base_marker != cand_marker {
        return false;
    }
    // Año: diferencia máxima de 1 año cuando ambos lo aportan.
    let cand_year = stremio::parse_year_from_release(&meta.release_info);
    if let (Some(a), Some(b)) = (base.year, cand_year) {
        if (a - b).abs() > 1 {
            return false;
        }
    }
    // Número de episodios: evita mezclar temporadas de longitudes muy distintas.
    let cand_eps = meta_episode_numbers(meta).len();
    let base_eps = base.episodes.len();
    if cand_eps > 0 && base_eps > 0 {
        let big = cand_eps.max(base_eps) as f32;
        let small = cand_eps.min(base_eps) as f32;
        if big > small * 2.0 + 2.0 {
            return false;
        }
    }
    true
}

fn meta_episode_numbers(meta: &StremioMeta) -> Vec<i32> {
    let mut nums: Vec<i32> = meta
        .videos
        .iter()
        .filter(|v| v.available != Some(false))
        .filter_map(|v| v.episode.or(v.number).filter(|n| *n > 0))
        .collect();
    nums.sort_unstable();
    nums.dedup();
    nums
}

fn record_entry(
    db: &Database,
    canonical_slug: &str,
    provider_key: &str,
    provider_id: &str,
    meta: &StremioMeta,
    mal_id: Option<i64>,
) {
    let eps = meta_episode_numbers(meta).len() as i32;
    let year = stremio::parse_year_from_release(&meta.release_info);
    let kind = stremio::kind_from_stremio(&meta.kind).to_string();
    let detail = stremio::meta_to_detail(
        provider_by_key_or_default(provider_key),
        provider_id,
        &stremio::provider_slug(provider_key, provider_id),
        meta,
    );
    db.upsert_provider_entry(&ProviderEntryRow {
        provider: provider_key.to_string(),
        provider_id: provider_id.to_string(),
        canonical_slug: canonical_slug.to_string(),
        title: if meta.name.trim().is_empty() {
            provider_id.to_string()
        } else {
            meta.name.trim().to_string()
        },
        cover: if meta.poster.is_empty() {
            meta.background.clone()
        } else {
            meta.poster.clone()
        },
        year: year.or(detail.year),
        kind: if kind.is_empty() { detail.kind } else { kind },
        episode_count: eps,
        mal_id,
    });
}

fn provider_by_key_or_default(key: &str) -> &'static ExternalProvider {
    stremio::provider_by_key(key).unwrap_or(&EXTERNAL_PROVIDERS[0])
}

async fn find_provider_match(
    addon: &StremioAddon,
    db: &Database,
    provider: &ExternalProvider,
    terms: &[String],
    base: &AnimeDetail,
    base_ref: Option<(&str, &str)>,
) -> Option<(String, StremioMeta)> {
    if terms.is_empty() {
        return None;
    }
    let mut queries: Vec<String> = Vec::new();
    let primary = clean_search_title(&terms[0]);
    if !primary.is_empty() {
        queries.push(primary.clone());
    }
    if let Some((before, _)) = primary.split_once(':') {
        let before = before.trim();
        if !before.is_empty() && before != primary {
            queries.push(before.to_string());
        }
    }
    if let Some(longest) = primary
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .max_by_key(|w| w.chars().count())
    {
        if !queries.iter().any(|q| q.eq_ignore_ascii_case(longest)) {
            queries.push(longest.to_string());
        }
    }
    let mut results: Vec<CatalogItem> = Vec::new();
    let mut used_query = String::new();
    for q in queries {
        let found = search_provider(addon, db, provider, &q).await;
        if !found.is_empty() {
            results = found;
            used_query = q;
            break;
        }
    }
    if results.is_empty() {
        return None;
    }
    let _ = used_query;
    let mut candidates: Vec<(String, String, f32)> = Vec::new();
    for item in results {
        let Some((p, id)) = stremio::split_external_slug(&item.slug) else {
            continue;
        };
        if p.key != provider.key {
            continue;
        }
        if let Some((bk, bid)) = base_ref {
            if bk == provider.key && bid == id {
                continue;
            }
        }
        let clean = clean_search_title(&item.title);
        let score = terms
            .iter()
            .map(|t| title_similarity(&clean, &clean_search_title(t)))
            .fold(0.0f32, f32::max);
        if score >= 0.45 {
            candidates.push((id.to_string(), item.title.clone(), score));
        }
    }
    candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    for (id, _title, _score) in candidates.into_iter().take(2) {
        let Ok(meta) = provider_meta(addon, db, provider.key, &id).await else {
            continue;
        };
        if candidate_matches_detail(&meta, base, terms) {
            return Some((id, meta));
        }
    }
    None
}

fn push_term(terms: &mut Vec<String>, raw: &str) {
    let cleaned = clean_search_title(raw);
    if cleaned.is_empty() {
        return;
    }
    if !terms
        .iter()
        .any(|t| normalize_title(t) == normalize_title(&cleaned))
    {
        terms.push(cleaned);
    }
}

fn collect_terms(detail: &AnimeDetail) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    push_term(&mut terms, &detail.title);
    for alt in &detail.alternative_titles {
        push_term(&mut terms, alt);
        if terms.len() >= 4 {
            break;
        }
    }
    terms
}

fn merge_provider_episodes(
    detail: &mut AnimeDetail,
    meta: &StremioMeta,
    provider_key: &str,
    provider_id: &str,
) -> usize {
    let provider = provider_by_key_or_default(provider_key);
    let slug = stremio::provider_slug(provider_key, provider_id);
    let other = stremio::meta_to_detail(provider, provider_id, &slug, meta);
    let mut added = 0;
    for ep in other.episodes {
        if !detail.episodes.iter().any(|e| e.number == ep.number) {
            detail.episodes.push(ep);
            added += 1;
        }
    }
    if added > 0 {
        detail.episodes.sort_by_key(|e| e.number);
    }
    added
}

async fn discover_into(
    addon: &StremioAddon,
    db: &Database,
    detail: &mut AnimeDetail,
    canonical_slug: &str,
    base_ref: Option<(&str, &str)>,
) {
    let terms = collect_terms(detail);
    if terms.is_empty() {
        return;
    }
    let (a, b, c, d) = tokio::join!(
        find_provider_match(addon, db, &EXTERNAL_PROVIDERS[0], &terms, detail, base_ref),
        find_provider_match(addon, db, &EXTERNAL_PROVIDERS[1], &terms, detail, base_ref),
        find_provider_match(addon, db, &EXTERNAL_PROVIDERS[2], &terms, detail, base_ref),
        find_provider_match(addon, db, &EXTERNAL_PROVIDERS[3], &terms, detail, base_ref),
    );
    let matches: Vec<(&ExternalProvider, Option<(String, StremioMeta)>)> = vec![
        (&EXTERNAL_PROVIDERS[0], a),
        (&EXTERNAL_PROVIDERS[1], b),
        (&EXTERNAL_PROVIDERS[2], c),
        (&EXTERNAL_PROVIDERS[3], d),
    ];
    for (provider, found) in matches {
        let Some((id, meta)) = found else {
            continue;
        };
        let added = merge_provider_episodes(detail, &meta, provider.key, &id);
        if added > 0 {
            tracing::debug!(
                "agregador: {} añadió {added} episodios a {}",
                provider.key,
                detail.title
            );
        }
        record_entry(db, canonical_slug, provider.key, &id, &meta, None);
    }
}

/// Descubre y fusiona episodios de otros proveedores para una ficha nativa (AnimeAV1).
pub async fn enrich_native_detail(addon: &StremioAddon, db: &Database, detail: &mut AnimeDetail) {
    let slug = detail.slug.clone();
    db.clear_provider_entries_for_slug(&slug);
    discover_into(addon, db, detail, &slug, None).await;
}

fn merge_anime_meta(
    primary: crate::models::AniMeta,
    fallback: crate::models::AniMeta,
) -> crate::models::AniMeta {
    let mut m = primary;
    if m.banner.is_none() {
        m.banner = fallback.banner;
    }
    if m.cover.is_none() {
        m.cover = fallback.cover;
    }
    if m.description.is_none() {
        m.description = fallback.description;
    }
    if m.genres.is_empty() {
        m.genres = fallback.genres;
    }
    if m.year.is_none() {
        m.year = fallback.year;
    }
    if m.episodes.is_none() {
        m.episodes = fallback.episodes;
    }
    if m.format.is_none() {
        m.format = fallback.format;
    }
    if m.mal_id.is_none() {
        m.mal_id = fallback.mal_id;
    }
    if m.title_romaji.is_none() {
        m.title_romaji = fallback.title_romaji;
    }
    if m.synonyms.is_empty() {
        m.synonyms = fallback.synonyms;
    }
    m
}

/// Ficha completa de un anime de un proveedor externo, con metadatos AniList validados,
/// proveedores adicionales descubiertos y episodios fusionados.
pub async fn provider_detail(
    providers: &ProviderHub,
    db: &Database,
    slug: &str,
) -> Result<DetailBundle, String> {
    let Some((provider, provider_id)) = stremio::split_external_slug(slug) else {
        return Err("proveedor externo desconocido".into());
    };
    let meta = provider_meta(&providers.stremio, db, provider.key, provider_id).await?;
    let mut detail = stremio::meta_to_detail(provider, provider_id, slug, &meta);
    let synthetic_meta = stremio::meta_to_anime_meta(&meta, detail.episodes.len());
    db.clear_provider_entries_for_slug(slug);
    let detail_for_meta = detail.clone();
    let (anilist_meta, ()) = tokio::join!(
        async {
            match providers.metadata.metadata_by_title(&detail_for_meta).await {
                Ok(m) => m,
                Err(e) => {
                    tracing::debug!("metadatos AniList no disponibles para {slug}: {e}");
                    None
                }
            }
        },
        async {
            discover_into(
                &providers.stremio,
                db,
                &mut detail,
                slug,
                Some((provider.key, provider_id)),
            )
            .await;
        }
    );
    let enriched_meta = match anilist_meta {
        Some(m) => merge_anime_meta(m, synthetic_meta),
        None => synthetic_meta,
    };
    if detail.mal_id.is_none() {
        detail.mal_id = enriched_meta.mal_id;
    }
    if let Some(mal_id) = detail.mal_id {
        if let Some(identity) = db.anime_id_map_by_mal(mal_id) {
            tracing::debug!(
                "identidad {slug}: mal={mal_id} anilist={:?} kitsu={:?} anidb={:?} imdb={:?}",
                identity.anilist_id,
                identity.kitsu_id,
                identity.anidb_id,
                identity.imdb_id
            );
        }
    }
    record_entry(
        db,
        slug,
        provider.key,
        provider_id,
        &meta,
        enriched_meta.mal_id,
    );
    Ok(DetailBundle {
        detail,
        meta: Some(enriched_meta),
    })
}

/// Une lotes de embeds conservando el orden y eliminando URLs repetidas.
fn merge_embed_lists(lists: Vec<Vec<Embed>>) -> Vec<Embed> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for list in lists {
        for e in list {
            if seen.insert(e.url.clone()) {
                out.push(e);
            }
        }
    }
    out
}

/// Fuentes directas del addon para un episodio. Consulta el proveedor base y todos los
/// proveedores asociados a la ficha en `provider_entries` (en paralelo), deduplicando URLs.
pub async fn episode_embeds(
    addon: &StremioAddon,
    db: &Database,
    slug: &str,
    episode: i32,
) -> Vec<Embed> {
    let mut refs: Vec<(String, String)> = Vec::new();
    if let Some((provider, id)) = stremio::split_external_slug(slug) {
        refs.push((provider.key.to_string(), id.to_string()));
    } else {
        refs.push(("animeav1".to_string(), slug.to_string()));
    }
    for row in db.provider_entries_for_slug(slug) {
        if !refs
            .iter()
            .any(|(p, id)| p == &row.provider && id == &row.provider_id)
        {
            refs.push((row.provider, row.provider_id));
        }
    }
    let mut set = tokio::task::JoinSet::new();
    for (provider_key, provider_id) in refs {
        let addon = addon.clone();
        set.spawn(async move {
            addon
                .episode_embeds(&provider_key, &provider_id, episode)
                .await
        });
    }
    let mut batches: Vec<Vec<Embed>> = Vec::new();
    while let Some(res) = set.join_next().await {
        match res {
            Ok(Ok(embeds)) => batches.push(embeds),
            Ok(Err(e)) => tracing::debug!("addon streams falló: {e}"),
            Err(e) => tracing::debug!("tarea de streams del addon falló: {e}"),
        }
    }
    merge_embed_lists(batches)
}

/// Entradas `(proveedor, id)` conocidas para una ficha (útil en diagnóstico y pruebas).
pub fn stored_provider_entries(db: &Database, slug: &str) -> Vec<ProviderEntryRow> {
    db.provider_entries_for_slug(slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{normalize_title, EpisodeRef};

    fn base_detail(title: &str, year: Option<i32>, episodes: &[i32]) -> AnimeDetail {
        AnimeDetail {
            id: 1,
            title: title.into(),
            slug: "base".into(),
            alternative_titles: vec![],
            status: String::new(),
            rating: None,
            kind: "TV Anime".into(),
            cover: String::new(),
            synopsis: String::new(),
            genres: vec![],
            year,
            start_date: None,
            end_date: None,
            mal_id: None,
            mature: false,
            votes: None,
            episodes: episodes
                .iter()
                .map(|n| EpisodeRef {
                    number: *n,
                    slug: format!("ep-{n}"),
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

    fn meta(name: &str, kind: &str, release: &str, eps: &[i32]) -> StremioMeta {
        StremioMeta {
            id: "x".into(),
            name: name.into(),
            kind: kind.into(),
            poster: "https://img/p.jpg".into(),
            background: "https://img/b.jpg".into(),
            description: "Sinopsis real".into(),
            release_info: release.into(),
            alternative_titles: vec![],
            genres: vec!["Drama".into()],
            language: "jpn".into(),
            website: String::new(),
            videos: eps
                .iter()
                .map(|n| crate::providers::stremio::StremioVideo {
                    id: format!("v-{n}"),
                    title: format!("Ep {n}"),
                    season: Some(1),
                    episode: Some(*n),
                    number: Some(*n),
                    thumbnail: String::new(),
                    available: Some(true),
                })
                .collect(),
        }
    }

    #[test]
    fn limpia_titulos_y_detecta_marcas_de_temporada() {
        assert_eq!(
            clean_search_title("Frieren: Más allá del final del viaje Latino"),
            "Frieren: Más allá del final del viaje"
        );
        assert_eq!(season_marker("Sousou no Frieren"), None);
        assert_eq!(
            season_marker("Sousou no Frieren 2nd Season"),
            Some("2nd season".into())
        );
        assert_eq!(
            season_marker("Black Clover Season 2"),
            Some("season 2".into())
        );
        assert_eq!(season_marker("Película de X"), Some("pelicula".into()));
        assert_eq!(season_marker("X: The Movie"), Some("movie".into()));
    }

    #[test]
    fn valida_coincidencias_sin_mezclar_temporadas_remakes_ni_peliculas() {
        let base = base_detail(
            "Sousou no Frieren",
            Some(2023),
            &(1..=28).collect::<Vec<_>>(),
        );
        let terms = vec!["Sousou no Frieren".to_string()];
        assert!(candidate_matches_detail(
            &meta(
                "Sousou no Frieren",
                "series",
                "2023",
                &(1..=28).collect::<Vec<_>>()
            ),
            &base,
            &terms
        ));
        // Otra temporada: rechazada.
        assert!(!candidate_matches_detail(
            &meta(
                "Sousou no Frieren 2nd Season",
                "series",
                "2024",
                &(1..=10).collect::<Vec<_>>()
            ),
            &base,
            &terms
        ));
        // Película: rechazada.
        assert!(!candidate_matches_detail(
            &meta("Sousou no Frieren Movie", "movie", "2023", &[]),
            &base,
            &terms
        ));
        // Remake con otro año: rechazado.
        assert!(!candidate_matches_detail(
            &meta(
                "Sousou no Frieren",
                "series",
                "2010",
                &(1..=28).collect::<Vec<_>>()
            ),
            &base,
            &terms
        ));
        // Título distinto: rechazado.
        assert!(!candidate_matches_detail(
            &meta("Chainsaw Man", "series", "2023", &[1, 2, 3]),
            &base,
            &terms
        ));
    }

    #[test]
    fn fusiona_episodios_faltantes_sin_duplicar() {
        let mut base = base_detail("Sousou no Frieren", Some(2023), &[1, 2, 3]);
        let extra = meta("Sousou no Frieren", "series", "2023", &[1, 2, 3, 4, 5]);
        assert_eq!(
            merge_provider_episodes(&mut base, &extra, "tioanime", "sousou-no-frieren"),
            2
        );
        let nums: Vec<i32> = base.episodes.iter().map(|e| e.number).collect();
        assert_eq!(nums, vec![1, 2, 3, 4, 5]);
        assert_eq!(
            merge_provider_episodes(&mut base, &extra, "tioanime", "sousou-no-frieren"),
            0
        );
    }

    #[test]
    fn registra_y_limpia_entradas_de_proveedores_por_ficha() {
        let db = Database::open_in_memory().unwrap();
        let m = meta("Sousou no Frieren", "series", "2023", &[1, 2, 3]);
        db.clear_provider_entries_for_slug("tioanime:sousou-no-frieren");
        record_entry(
            &db,
            "tioanime:sousou-no-frieren",
            "tioanime",
            "sousou-no-frieren",
            &m,
            Some(52991),
        );
        record_entry(
            &db,
            "tioanime:sousou-no-frieren",
            "henaojara",
            "sousou-no-frieren",
            &m,
            None,
        );
        let rows = stored_provider_entries(&db, "tioanime:sousou-no-frieren");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].episode_count, 3);
        assert_eq!(rows[0].year, Some(2023));
        db.clear_provider_entries_for_slug("tioanime:sousou-no-frieren");
        assert!(stored_provider_entries(&db, "tioanime:sousou-no-frieren").is_empty());
    }

    #[test]
    fn fuentes_de_varios_proveedores_se_unen_sin_repetir_url() {
        let mk = |name: &str, url: &str| Embed {
            name: name.into(),
            url: url.into(),
            audio: "SUB".into(),
            direct: true,
            referer: None,
            user_agent: None,
            language: "sub".into(),
            quality: String::new(),
        };
        let merged = merge_embed_lists(vec![
            vec![
                mk("AnimeAV1 · YourUpload", "https://cdn/1.mp4"),
                mk("AnimeAV1 · MP4Upload", "https://cdn/2.mp4"),
            ],
            vec![
                mk("TioAnime · YourUpload", "https://cdn/1.mp4"),
                mk("Henaojara · Uqload", "https://cdn/3.m3u8"),
            ],
        ]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].name, "AnimeAV1 · YourUpload");
        assert_eq!(merged[2].name, "Henaojara · Uqload");
    }

    #[test]
    fn terminos_incluyen_titulo_y_alternativos_sin_duplicar() {
        let mut d = base_detail("Sousou no Frieren", Some(2023), &[1]);
        d.alternative_titles = vec![
            "Sousou no Frieren".into(),
            "Frieren: Beyond Journey's End".into(),
            "葬送のフリーレン".into(),
        ];
        let terms = collect_terms(&d);
        assert_eq!(terms[0], "Sousou no Frieren");
        assert!(terms.contains(&"Frieren: Beyond Journey's End".to_string()));
        assert_eq!(
            terms
                .iter()
                .filter(|t| normalize_title(t) == normalize_title("Sousou no Frieren"))
                .count(),
            1
        );
    }
}
