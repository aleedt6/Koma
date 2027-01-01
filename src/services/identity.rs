//! Correspondencias universales de animes (Fribb/anime-lists) cacheadas en SQLite.
//!
//! El archivo `anime-list-full.json` relaciona MyAnimeList, AniList, Kitsu, AniDB,
//! IMDb y TMDB. Se descarga en segundo plano como máximo una vez cada 7 días y se
//! guarda en la tabla `anime_id_map`; si la red falla se conserva la caché anterior.

use crate::database::{AnimeIdMapEntry, CacheTable, Database};
use crate::services::network::HttpClient;
use serde::Deserialize;
use std::collections::HashMap;

pub const AUTH_URL: &str =
    "https://raw.githubusercontent.com/Fribb/anime-lists/master/anime-list-full.json";
const TTL_SECS: i64 = 7 * 24 * 60 * 60;
const SYNC_KEY: &str = "identity:fribb:updated";

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ImdbField {
    One(String),
    Many(Vec<String>),
}

impl ImdbField {
    fn first(&self) -> Option<String> {
        match self {
            ImdbField::One(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            ImdbField::Many(v) => v
                .iter()
                .find(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string()),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TmdbValue {
    One(i64),
    Many(Vec<i64>),
}

impl TmdbValue {
    fn first(&self) -> Option<i64> {
        match self {
            TmdbValue::One(n) if *n > 0 => Some(*n),
            TmdbValue::Many(v) => v.iter().copied().find(|n| *n > 0),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TmdbField {
    One(i64),
    Map(HashMap<String, TmdbValue>),
}

impl TmdbField {
    fn any(&self) -> Option<i64> {
        match self {
            TmdbField::One(n) if *n > 0 => Some(*n),
            TmdbField::Map(m) => m
                .get("tv")
                .and_then(TmdbValue::first)
                .or_else(|| m.get("movie").and_then(TmdbValue::first)),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct FribbRaw {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    mal_id: Option<i64>,
    #[serde(default)]
    anilist_id: Option<i64>,
    #[serde(default)]
    kitsu_id: Option<i64>,
    #[serde(default)]
    anidb_id: Option<i64>,
    #[serde(default)]
    imdb_id: Option<ImdbField>,
    #[serde(default)]
    themoviedb_id: Option<TmdbField>,
}

/// Convierte el JSON de Fribb `anime-list-full.json` en filas para `anime_id_map`.
pub fn parse_fribb(json: &str) -> Result<Vec<AnimeIdMapEntry>, String> {
    let raw: Vec<FribbRaw> =
        serde_json::from_str(json).map_err(|e| format!("anime-list-full.json inválido: {e}"))?;
    let mut out = Vec::with_capacity(raw.len());
    for r in raw {
        if r.mal_id.is_none() && r.anilist_id.is_none() && r.kitsu_id.is_none() {
            continue;
        }
        let imdb = r.imdb_id.as_ref().and_then(ImdbField::first);
        let tmdb = r.themoviedb_id.as_ref().and_then(TmdbField::any);
        let map_key = if let Some(m) = r.mal_id {
            format!("mal:{m}")
        } else if let Some(a) = r.anilist_id {
            format!("anilist:{a}")
        } else if let Some(k) = r.kitsu_id {
            format!("kitsu:{k}")
        } else if let Some(a) = r.anidb_id {
            format!("anidb:{a}")
        } else if let Some(i) = &imdb {
            format!("imdb:{i}")
        } else {
            continue;
        };
        out.push(AnimeIdMapEntry {
            map_key,
            kind: r.kind.trim().to_ascii_uppercase(),
            mal_id: r.mal_id,
            anilist_id: r.anilist_id,
            kitsu_id: r.kitsu_id,
            anidb_id: r.anidb_id,
            imdb_id: imdb,
            tmdb_id: tmdb,
        });
    }
    Ok(out)
}

/// Descarga y guarda las correspondencias si la caché tiene más de 7 días. Se ejecuta en
/// segundo plano; cualquier error se registra sin interrumpir la aplicación.
pub async fn sync_identity_cache(http: &HttpClient, db: &Database) -> Result<usize, String> {
    let fresh = db
        .cache_get(CacheTable::Metadata, SYNC_KEY, Some(TTL_SECS))
        .is_some();
    if fresh && db.anime_id_map_count() > 0 {
        return Ok(0);
    }
    let text = http
        .get_text(AUTH_URL, &[("Accept", "application/json")])
        .await
        .map_err(|e| format!("no se pudo descargar anime-list-full.json: {e}"))?;
    let entries = tokio::task::spawn_blocking(move || parse_fribb(&text))
        .await
        .map_err(|e| format!("tarea de análisis falló: {e}"))??;
    let count = entries.len();
    db.replace_anime_id_map(&entries)
        .map_err(|e| format!("no se pudo guardar anime_id_map: {e}"))?;
    let _ = db.cache_put(CacheTable::Metadata, SYNC_KEY, "1");
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_correspondencias_reales() {
        let json = r#"[
            {"type":"TV","anidb_id":1,"anilist_id":290,"kitsu_id":265,"mal_id":290,
             "imdb_id":["tt0286390"],"themoviedb_id":{"tv":26209},"season":{"tvdb":1}},
            {"type":"OVA","anidb_id":2,"anilist_id":300,"mal_id":300,
             "themoviedb_id":{"movie":[12345]}},
            {"type":"ONA","anilist_id":301,"mal_id":301,"themoviedb_id":777},
            {"type":"SPECIAL","anilist_id":142051,"kitsu_id":47450,"mal_id":51478},
            {"type":"TV"}
        ]"#;
        let rows = parse_fribb(json).expect("json válido");
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].map_key, "mal:290");
        assert_eq!(rows[0].anilist_id, Some(290));
        assert_eq!(rows[0].kitsu_id, Some(265));
        assert_eq!(rows[0].imdb_id.as_deref(), Some("tt0286390"));
        assert_eq!(rows[0].tmdb_id, Some(26209));
        assert_eq!(rows[0].kind, "TV");
        assert_eq!(rows[1].tmdb_id, Some(12345));
        assert_eq!(rows[2].tmdb_id, Some(777));
        assert_eq!(rows[3].imdb_id, None);
        // La entrada sin identificadores utilizable se descarta.
        assert!(!rows.iter().any(|r| r.map_key.is_empty()));
    }

    #[test]
    fn persiste_en_sqlite_y_consulta_por_mal() {
        let db = Database::open_in_memory().unwrap();
        let rows = parse_fribb(
            r#"[{"type":"TV","mal_id":20,"anilist_id":20,"kitsu_id":12,"anidb_id":240}]"#,
        )
        .unwrap();
        assert_eq!(db.replace_anime_id_map(&rows).unwrap(), 1);
        assert_eq!(db.anime_id_map_count(), 1);
        let e = db.anime_id_map_by_mal(20).unwrap();
        assert_eq!(e.kitsu_id, Some(12));
        assert_eq!(e.anidb_id, Some(240));
    }
}
