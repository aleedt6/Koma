//! Persistencia local en SQLite: favoritos, historial, progreso, preferencias y cachés.

pub mod migrations;

use crate::core::config::Config;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Favorite {
    pub anime_id: i64,
    pub slug: String,
    pub title: String,
    pub cover: String,
    pub kind: String,
    pub synopsis: String,
    pub year: Option<i32>,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnimeStateRow {
    pub anime_id: i64,
    pub slug: String,
    pub title: String,
    pub cover: String,
    pub kind: String,
    pub year: Option<i32>,
    pub last_episode: Option<i32>,
    pub last_episode_title: Option<String>,
    pub episode_count: i32,
    pub completed: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EpisodeProgressRow {
    pub anime_id: i64,
    pub episode: i32,
    pub position: f64,
    pub duration: f64,
    pub watched: bool,
    pub episode_title: Option<String>,
    pub thumbnail: String,
    pub updated_at: i64,
}

/// Datos que la app guarda al reproducir o pausar.
#[derive(Debug, Clone)]
pub struct ProgressUpdate {
    pub anime_id: i64,
    pub slug: String,
    pub title: String,
    pub cover: String,
    pub kind: String,
    pub year: Option<i32>,
    pub episode: i32,
    pub episode_title: Option<String>,
    pub thumbnail: String,
    pub position: f64,
    pub duration: f64,
    /// `Some(true)` marca el episodio como visto; `None` conserva el estado previo.
    pub watched: Option<bool>,
    pub episode_count: i32,
}

/// Metadatos mínimos del anime para marcar episodios como vistos sin reproducirlos.
#[derive(Debug, Clone)]
pub struct AnimeMarkContext {
    pub anime_id: i64,
    pub slug: String,
    pub title: String,
    pub cover: String,
    pub kind: String,
    pub year: Option<i32>,
    pub episode_count: i32,
}

/// Episodio que se marca o desmarca manualmente como visto.
#[derive(Debug, Clone)]
pub struct EpisodeMark {
    pub episode: i32,
    pub title: Option<String>,
    pub thumbnail: String,
    pub duration: f64,
}

/// Elemento listo para la fila "Continuar viendo".
#[derive(Debug, Clone, PartialEq)]
pub struct ContinueItem {
    pub state: AnimeStateRow,
    pub episode: i32,
    pub position: f64,
    pub duration: f64,
    pub thumbnail: String,
}

/// Estadísticas locales de reproducción por proveedor/servidor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ServerStatRow {
    pub provider: String,
    pub server: String,
    pub attempts: i64,
    pub successes: i64,
    pub errors: i64,
    pub interruptions: i64,
    pub avg_startup_ms: Option<f64>,
    pub avg_buffering_ms: Option<f64>,
    pub resolutions: Vec<String>,
    pub last_success_at: Option<i64>,
    pub last_error_at: Option<i64>,
}

/// Correspondencia de identificadores externos (Fribb/anime-lists).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnimeIdMapEntry {
    pub map_key: String,
    pub kind: String,
    pub mal_id: Option<i64>,
    pub anilist_id: Option<i64>,
    pub kitsu_id: Option<i64>,
    pub anidb_id: Option<i64>,
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<i64>,
}

/// Entrada de proveedor externo asociada a una ficha canónica.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderEntryRow {
    pub provider: String,
    pub provider_id: String,
    pub canonical_slug: String,
    pub title: String,
    pub cover: String,
    pub year: Option<i32>,
    pub kind: String,
    pub episode_count: i32,
    pub mal_id: Option<i64>,
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        let current: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if current > 0 && current < migrations::latest_version() {
            // Copia de respaldo antes de aplicar migraciones aditivas sobre datos reales.
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "koma.db".into());
            let backup = path.with_file_name(format!("{file_name}.bak-v{current}"));
            if !backup.exists() {
                let _ = conn.pragma_update(None, "wal_checkpoint", "TRUNCATE");
                match std::fs::copy(path, &backup) {
                    Ok(_) => tracing::info!("copia de respaldo de la base: {}", backup.display()),
                    Err(e) => tracing::warn!(
                        "no se pudo crear la copia de respaldo {}: {e}",
                        backup.display()
                    ),
                }
            }
        }
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "synchronous", "NORMAL").ok();
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrations::apply(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    // ---------------------------------------------------------------- ajustes

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO settings(key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now_unix()],
        )?;
        Ok(())
    }

    pub fn load_config(&self) -> Config {
        let mut cfg = self
            .get_setting("config")
            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
            .unwrap_or_default();
        cfg.clamp();
        cfg
    }

    pub fn save_config(&self, cfg: &Config) -> Result<()> {
        let json = serde_json::to_string(cfg).unwrap_or_else(|_| "{}".into());
        self.set_setting("config", &json)
    }

    // -------------------------------------------------------------- favoritos

    pub fn is_favorite(&self, anime_id: i64) -> bool {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT 1 FROM favorites WHERE anime_id = ?1",
            params![anime_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some()
    }

    /// Añade o quita un favorito. Devuelve `true` si queda guardado.
    pub fn toggle_favorite(&self, fav: &Favorite) -> Result<bool> {
        let conn = self.conn.lock();
        let exists = conn
            .query_row(
                "SELECT 1 FROM favorites WHERE anime_id = ?1",
                params![fav.anime_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if exists {
            conn.execute(
                "DELETE FROM favorites WHERE anime_id = ?1",
                params![fav.anime_id],
            )?;
            Ok(false)
        } else {
            conn.execute(
                "INSERT INTO favorites(anime_id, slug, title, cover, kind, synopsis, year, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(anime_id) DO UPDATE SET
                    slug = excluded.slug, title = excluded.title, cover = excluded.cover,
                    kind = excluded.kind, synopsis = excluded.synopsis, year = excluded.year,
                    added_at = excluded.added_at",
                params![
                    fav.anime_id,
                    fav.slug,
                    fav.title,
                    fav.cover,
                    fav.kind,
                    fav.synopsis,
                    fav.year,
                    if fav.added_at > 0 { fav.added_at } else { now_unix() }
                ],
            )?;
            Ok(true)
        }
    }

    pub fn remove_favorite(&self, anime_id: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM favorites WHERE anime_id = ?1",
            params![anime_id],
        )?;
        Ok(())
    }

    pub fn favorites(&self) -> Vec<Favorite> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare(
            "SELECT anime_id, slug, title, cover, kind, synopsis, year, added_at
             FROM favorites ORDER BY added_at DESC",
        ) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        let rows = stmt.query_map([], |r| {
            Ok(Favorite {
                anime_id: r.get(0)?,
                slug: r.get(1)?,
                title: r.get(2)?,
                cover: r.get(3)?,
                kind: r.get(4)?,
                synopsis: r.get(5)?,
                year: r.get(6)?,
                added_at: r.get(7)?,
            })
        });
        let out: Vec<Favorite> = match rows {
            Ok(iter) => iter.flatten().collect(),
            Err(_) => vec![],
        };
        out
    }

    // ------------------------------------------------------ estado y progreso

    pub fn anime_state(&self, anime_id: i64) -> Option<AnimeStateRow> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT anime_id, slug, title, cover, kind, year, last_episode, last_episode_title,
                    episode_count, completed, updated_at
             FROM anime_state WHERE anime_id = ?1",
            params![anime_id],
            map_state_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn anime_states(&self) -> Vec<AnimeStateRow> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare(
            "SELECT anime_id, slug, title, cover, kind, year, last_episode, last_episode_title,
                    episode_count, completed, updated_at
             FROM anime_state ORDER BY updated_at DESC, rowid DESC",
        ) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        let out: Vec<AnimeStateRow> = match stmt.query_map([], map_state_row) {
            Ok(iter) => iter.flatten().collect(),
            Err(_) => vec![],
        };
        out
    }

    pub fn episode_progress(&self, anime_id: i64, episode: i32) -> Option<EpisodeProgressRow> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT anime_id, episode, position, duration, watched, episode_title, thumbnail, updated_at
             FROM episode_progress WHERE anime_id = ?1 AND episode = ?2",
            params![anime_id, episode],
            map_progress_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn episode_progress_all(&self, anime_id: i64) -> HashMap<i32, EpisodeProgressRow> {
        let conn = self.conn.lock();
        let mut out = HashMap::new();
        let mut stmt = match conn.prepare(
            "SELECT anime_id, episode, position, duration, watched, episode_title, thumbnail, updated_at
             FROM episode_progress WHERE anime_id = ?1",
        ) {
            Ok(s) => s,
            Err(_) => return out,
        };
        if let Ok(iter) = stmt.query_map(params![anime_id], map_progress_row) {
            for row in iter.flatten() {
                out.insert(row.episode, row);
            }
        }
        out
    }

    /// Guarda el progreso de un episodio y actualiza el estado del anime en una transacción.
    pub fn save_progress(&self, up: &ProgressUpdate) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let now = now_unix();
        let existing: Option<(bool, Option<String>, String)> = tx
            .query_row(
                "SELECT watched, episode_title, thumbnail FROM episode_progress
                 WHERE anime_id = ?1 AND episode = ?2",
                params![up.anime_id, up.episode],
                |r| Ok((r.get::<_, i64>(0)? != 0, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let prev_watched = existing.as_ref().map(|e| e.0).unwrap_or(false);
        let watched = up.watched.unwrap_or(false) || prev_watched;
        let title = up
            .episode_title
            .clone()
            .or_else(|| existing.as_ref().and_then(|e| e.1.clone()));
        let thumb = if up.thumbnail.is_empty() {
            existing.map(|e| e.2).unwrap_or_default()
        } else {
            up.thumbnail.clone()
        };
        tx.execute(
            "INSERT INTO episode_progress(anime_id, episode, position, duration, watched, episode_title, thumbnail, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(anime_id, episode) DO UPDATE SET
                position = excluded.position,
                duration = CASE WHEN excluded.duration > 0 THEN excluded.duration ELSE episode_progress.duration END,
                watched = MAX(episode_progress.watched, excluded.watched),
                episode_title = COALESCE(excluded.episode_title, episode_progress.episode_title),
                thumbnail = CASE WHEN excluded.thumbnail <> '' THEN excluded.thumbnail ELSE episode_progress.thumbnail END,
                updated_at = excluded.updated_at",
            params![
                up.anime_id,
                up.episode,
                up.position.max(0.0),
                up.duration.max(0.0),
                watched as i64,
                title,
                thumb,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO anime_state(anime_id, slug, title, cover, kind, year, last_episode, last_episode_title, episode_count, completed, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)
             ON CONFLICT(anime_id) DO UPDATE SET
                slug = excluded.slug, title = excluded.title, cover = excluded.cover,
                kind = excluded.kind, year = excluded.year, last_episode = excluded.last_episode,
                last_episode_title = excluded.last_episode_title,
                episode_count = MAX(anime_state.episode_count, excluded.episode_count),
                updated_at = excluded.updated_at",
            params![
                up.anime_id,
                up.slug,
                up.title,
                up.cover,
                up.kind,
                up.year,
                up.episode,
                title,
                up.episode_count.max(0),
                now
            ],
        )?;
        update_completed(&tx, up.anime_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Marca (`watched = true`) o desmarca (`false`) como vistos un conjunto de episodios sin
    /// pasar por el reproductor.
    ///
    /// - Al marcar: el episodio queda `watched = 1` (con la duración conocida como posición) y
    ///   `last_episode` avanza al mayor episodio marcado.
    /// - Al desmarcar: el episodio deja de estar visto y pierde el progreso parcial;
    ///   `last_episode` se recalcula con el mayor episodio que conserve actividad.
    /// - En ambos casos se recalcula `completed` (todos los episodios del anime vistos), por lo
    ///   que el anime pasa solo entre «En progreso» y «Finalizados».
    pub fn set_episodes_watched(
        &self,
        ctx: &AnimeMarkContext,
        marks: &[EpisodeMark],
        watched: bool,
    ) -> Result<()> {
        if marks.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let now = now_unix();
        tx.execute(
            "INSERT INTO anime_state(anime_id, slug, title, cover, kind, year, last_episode, last_episode_title, episode_count, completed, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7, 0, ?8)
             ON CONFLICT(anime_id) DO UPDATE SET
                slug = excluded.slug, title = excluded.title, cover = excluded.cover,
                kind = excluded.kind, year = excluded.year,
                episode_count = MAX(anime_state.episode_count, excluded.episode_count),
                updated_at = excluded.updated_at",
            params![
                ctx.anime_id,
                ctx.slug,
                ctx.title,
                ctx.cover,
                ctx.kind,
                ctx.year,
                ctx.episode_count.max(0),
                now
            ],
        )?;
        for m in marks {
            if watched {
                let dur = m.duration.max(0.0);
                tx.execute(
                    "INSERT INTO episode_progress(anime_id, episode, position, duration, watched, episode_title, thumbnail, updated_at)
                     VALUES (?1, ?2, ?3, ?3, 1, ?4, ?5, ?6)
                     ON CONFLICT(anime_id, episode) DO UPDATE SET
                        watched = 1,
                        position = CASE WHEN excluded.duration > 0 THEN excluded.position ELSE episode_progress.position END,
                        duration = CASE WHEN excluded.duration > 0 THEN excluded.duration ELSE episode_progress.duration END,
                        episode_title = COALESCE(excluded.episode_title, episode_progress.episode_title),
                        thumbnail = CASE WHEN excluded.thumbnail <> '' THEN excluded.thumbnail ELSE episode_progress.thumbnail END,
                        updated_at = excluded.updated_at",
                    params![ctx.anime_id, m.episode, dur, m.title, m.thumbnail, now],
                )?;
            } else {
                tx.execute(
                    "UPDATE episode_progress SET watched = 0, position = 0, updated_at = ?3
                     WHERE anime_id = ?1 AND episode = ?2",
                    params![ctx.anime_id, m.episode, now],
                )?;
            }
        }
        if watched {
            if let Some(top) = marks.iter().max_by_key(|m| m.episode) {
                tx.execute(
                    "UPDATE anime_state SET last_episode = ?2, last_episode_title = ?3, updated_at = ?4
                     WHERE anime_id = ?1 AND (last_episode IS NULL OR last_episode < ?2)",
                    params![ctx.anime_id, top.episode, top.title, now],
                )?;
            }
        } else {
            tx.execute(
                "UPDATE anime_state SET
                    last_episode = (SELECT MAX(episode) FROM episode_progress WHERE anime_id = ?1 AND (watched = 1 OR position > 0)),
                    last_episode_title = (SELECT episode_title FROM episode_progress WHERE anime_id = ?1 AND (watched = 1 OR position > 0) ORDER BY episode DESC LIMIT 1),
                    updated_at = ?2
                 WHERE anime_id = ?1",
                params![ctx.anime_id, now],
            )?;
        }
        update_completed(&tx, ctx.anime_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Elimina todo el progreso de un anime (episodios y estado): desaparece de «En progreso»,
    /// «Finalizados» y «Continuar viendo». Los favoritos de Mi lista no se modifican.
    pub fn remove_anime_progress(&self, anime_id: i64) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM episode_progress WHERE anime_id = ?1",
            params![anime_id],
        )?;
        tx.execute(
            "DELETE FROM anime_state WHERE anime_id = ?1",
            params![anime_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Filas para "Continuar viendo": anime no finalizados con un episodio a medias.
    pub fn continue_watching(&self) -> Vec<ContinueItem> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare(
            "SELECT s.anime_id, s.slug, s.title, s.cover, s.kind, s.year, s.last_episode, s.last_episode_title,
                    s.episode_count, s.completed, s.updated_at,
                    p.episode, p.position, p.duration, p.thumbnail
             FROM anime_state s
             JOIN episode_progress p ON p.anime_id = s.anime_id AND p.episode = s.last_episode
             WHERE s.completed = 0 AND p.watched = 0 AND p.position > 0
             ORDER BY s.updated_at DESC, s.rowid DESC",
        ) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        let mapped = stmt.query_map([], |r| {
            let state = map_state_row(r)?;
            let episode: i32 = r.get(11)?;
            let position: f64 = r.get(12)?;
            let duration: f64 = r.get(13)?;
            let thumbnail: String = r.get(14)?;
            Ok(ContinueItem {
                state,
                episode,
                position,
                duration,
                thumbnail,
            })
        });
        let out: Vec<ContinueItem> = match mapped {
            Ok(iter) => iter.flatten().collect(),
            Err(_) => vec![],
        };
        out
    }

    // ------------------------------------------------------------- cachés

    pub fn cache_get(&self, table: CacheTable, key: &str, ttl_secs: Option<i64>) -> Option<String> {
        let conn = self.conn.lock();
        let sql = match table {
            CacheTable::Metadata => "SELECT payload, updated_at FROM metadata_cache WHERE key = ?1",
            CacheTable::Catalog => "SELECT payload, updated_at FROM catalog_cache WHERE key = ?1",
        };
        let (payload, updated_at): (String, i64) = conn
            .query_row(sql, params![key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten()?;
        if let Some(ttl) = ttl_secs {
            if now_unix() - updated_at > ttl {
                return None;
            }
        }
        Some(payload)
    }

    pub fn cache_put(&self, table: CacheTable, key: &str, payload: &str) -> Result<()> {
        let conn = self.conn.lock();
        let sql = match table {
            CacheTable::Metadata => {
                "INSERT INTO metadata_cache(key, payload, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET payload = excluded.payload, updated_at = excluded.updated_at"
            }
            CacheTable::Catalog => {
                "INSERT INTO catalog_cache(key, payload, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET payload = excluded.payload, updated_at = excluded.updated_at"
            }
        };
        conn.execute(sql, params![key, payload, now_unix()])?;
        Ok(())
    }

    pub fn clear_response_cache(&self) -> Result<usize> {
        let conn = self.conn.lock();
        let a = conn.execute("DELETE FROM metadata_cache", [])?;
        let b = conn.execute("DELETE FROM catalog_cache", [])?;
        let c = conn.execute("DELETE FROM skip_times", [])?;
        let d = conn.execute("DELETE FROM skip_rules", [])?;
        Ok(a + b + c + d)
    }

    // ------------------------------------------- caché de AniSkip (tiempos de salto)

    pub fn skip_cache_get(&self, key: &str, ttl_secs: Option<i64>) -> Option<String> {
        self.timed_cache_get("skip_times", "cache_key", key, ttl_secs)
    }

    pub fn skip_cache_put(&self, key: &str, payload: &str) -> Result<()> {
        self.timed_cache_put("skip_times", "cache_key", key, payload)
    }

    pub fn skip_rules_get(&self, mal_id: i64, ttl_secs: Option<i64>) -> Option<String> {
        self.timed_cache_get("skip_rules", "mal_id", &mal_id.to_string(), ttl_secs)
    }

    pub fn skip_rules_put(&self, mal_id: i64, payload: &str) -> Result<()> {
        self.timed_cache_put("skip_rules", "mal_id", &mal_id.to_string(), payload)
    }

    fn timed_cache_get(
        &self,
        table: &str,
        key_col: &str,
        key: &str,
        ttl_secs: Option<i64>,
    ) -> Option<String> {
        let conn = self.conn.lock();
        let sql = format!("SELECT payload, updated_at FROM {table} WHERE {key_col} = ?1");
        let (payload, updated_at): (String, i64) = conn
            .query_row(&sql, params![key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten()?;
        if let Some(ttl) = ttl_secs {
            if now_unix() - updated_at > ttl {
                return None;
            }
        }
        Some(payload)
    }

    fn timed_cache_put(&self, table: &str, key_col: &str, key: &str, payload: &str) -> Result<()> {
        let conn = self.conn.lock();
        let sql = format!(
            "INSERT INTO {table}({key_col}, payload, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT({key_col}) DO UPDATE SET payload = excluded.payload, updated_at = excluded.updated_at"
        );
        conn.execute(&sql, params![key, payload, now_unix()])?;
        Ok(())
    }

    // --------------------------------------------------- enlaces entre proveedores

    pub fn link_put(
        &self,
        mal_id: i64,
        slug: &str,
        animeav1_id: Option<i64>,
        title: &str,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO provider_links(mal_id, slug, animeav1_id, title, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(mal_id) DO UPDATE SET slug = excluded.slug, animeav1_id = excluded.animeav1_id,
                title = excluded.title, updated_at = excluded.updated_at",
            params![mal_id, slug, animeav1_id, title, now_unix()],
        )?;
        Ok(())
    }

    pub fn link_get_by_mal(&self, mal_id: i64) -> Option<String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT slug FROM provider_links WHERE mal_id = ?1",
            params![mal_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn links_by_mal(&self, mal_ids: &[i64]) -> HashMap<i64, String> {
        let conn = self.conn.lock();
        let mut out = HashMap::new();
        for id in mal_ids {
            if let Ok(slug) = conn.query_row(
                "SELECT slug FROM provider_links WHERE mal_id = ?1",
                params![id],
                |r| r.get::<_, String>(0),
            ) {
                out.insert(*id, slug);
            }
        }
        out
    }

    pub fn link_get_by_slug(&self, slug: &str) -> Option<i64> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT mal_id FROM provider_links WHERE slug = ?1 ORDER BY updated_at DESC LIMIT 1",
            params![slug],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }
    // ------------------------------------------------- estadísticas de servidores

    pub fn record_server_attempt(&self, provider: &str, server: &str) {
        let conn = self.conn.lock();
        let now = now_unix();
        let _ = conn.execute(
            "INSERT INTO server_stats(provider, server, attempts, updated_at)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(provider, server) DO UPDATE SET
                attempts = attempts + 1, updated_at = ?3",
            params![provider, server, now],
        );
    }

    pub fn record_server_success(
        &self,
        provider: &str,
        server: &str,
        startup_ms: Option<u64>,
        buffering_ms: Option<u64>,
        resolution: Option<&str>,
    ) {
        let conn = self.conn.lock();
        let now = now_unix();
        let startup = startup_ms.unwrap_or(0) as i64;
        let startup_samples = i64::from(startup_ms.is_some());
        let buffering = buffering_ms.unwrap_or(0) as i64;
        let buffering_samples = i64::from(buffering_ms.is_some());
        let resolution = resolution.unwrap_or("").trim();
        let _ = conn.execute(
            "INSERT INTO server_stats(provider, server, successes, total_startup_ms, startup_samples,
                                      total_buffering_ms, buffering_samples, resolutions, last_success_at, updated_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(provider, server) DO UPDATE SET
                successes = successes + 1,
                total_startup_ms = total_startup_ms + excluded.total_startup_ms,
                startup_samples = startup_samples + excluded.startup_samples,
                total_buffering_ms = total_buffering_ms + excluded.total_buffering_ms,
                buffering_samples = buffering_samples + excluded.buffering_samples,
                resolutions = CASE
                    WHEN excluded.resolutions = '' THEN resolutions
                    WHEN resolutions = '' THEN excluded.resolutions
                    WHEN instr(',' || resolutions || ',', ',' || excluded.resolutions || ',') > 0 THEN resolutions
                    ELSE resolutions || ',' || excluded.resolutions
                END,
                last_success_at = excluded.last_success_at,
                updated_at = excluded.updated_at",
            params![
                provider,
                server,
                startup,
                startup_samples,
                buffering,
                buffering_samples,
                resolution,
                now
            ],
        );
    }

    pub fn record_server_error(&self, provider: &str, server: &str) {
        let conn = self.conn.lock();
        let now = now_unix();
        let _ = conn.execute(
            "INSERT INTO server_stats(provider, server, errors, last_error_at, updated_at)
             VALUES (?1, ?2, 1, ?3, ?3)
             ON CONFLICT(provider, server) DO UPDATE SET
                errors = errors + 1, last_error_at = ?3, updated_at = ?3",
            params![provider, server, now],
        );
    }

    pub fn record_server_interruption(
        &self,
        provider: &str,
        server: &str,
        buffering_ms: Option<u64>,
    ) {
        let conn = self.conn.lock();
        let now = now_unix();
        let buffering = buffering_ms.unwrap_or(0) as i64;
        let samples = i64::from(buffering_ms.is_some());
        let _ = conn.execute(
            "INSERT INTO server_stats(provider, server, interruptions, total_buffering_ms,
                                      buffering_samples, updated_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5)
             ON CONFLICT(provider, server) DO UPDATE SET
                interruptions = interruptions + 1,
                total_buffering_ms = total_buffering_ms + excluded.total_buffering_ms,
                buffering_samples = buffering_samples + excluded.buffering_samples,
                updated_at = excluded.updated_at",
            params![provider, server, buffering, samples, now],
        );
    }

    pub fn server_stats(&self) -> Vec<ServerStatRow> {
        let conn = self.conn.lock();
        let Ok(mut stmt) = conn.prepare(
            "SELECT provider, server, attempts, successes, errors, interruptions,
                    total_startup_ms, startup_samples, total_buffering_ms, buffering_samples,
                    resolutions, last_success_at, last_error_at
             FROM server_stats ORDER BY provider, server",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], |r| {
            let startup_total: i64 = r.get(6)?;
            let startup_samples: i64 = r.get(7)?;
            let buffering_total: i64 = r.get(8)?;
            let buffering_samples: i64 = r.get(9)?;
            let resolutions: String = r.get(10)?;
            Ok(ServerStatRow {
                provider: r.get(0)?,
                server: r.get(1)?,
                attempts: r.get(2)?,
                successes: r.get(3)?,
                errors: r.get(4)?,
                interruptions: r.get(5)?,
                avg_startup_ms: (startup_samples > 0)
                    .then_some(startup_total as f64 / startup_samples as f64),
                avg_buffering_ms: (buffering_samples > 0)
                    .then_some(buffering_total as f64 / buffering_samples as f64),
                resolutions: resolutions
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
                last_success_at: r.get(11)?,
                last_error_at: r.get(12)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    pub fn server_stats_map(&self) -> HashMap<(String, String), ServerStatRow> {
        self.server_stats()
            .into_iter()
            .map(|r| ((r.provider.clone(), r.server.clone()), r))
            .collect()
    }

    // ---------------------------------------------------- identidad multiproveedor

    pub fn replace_anime_id_map(&self, entries: &[AnimeIdMapEntry]) -> Result<usize> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM anime_id_map", [])?;
        let now = now_unix();
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO anime_id_map(map_key, kind, mal_id, anilist_id, kitsu_id,
                                                      anidb_id, imdb_id, tmdb_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for e in entries {
                stmt.execute(params![
                    e.map_key,
                    e.kind,
                    e.mal_id,
                    e.anilist_id,
                    e.kitsu_id,
                    e.anidb_id,
                    e.imdb_id,
                    e.tmdb_id,
                    now
                ])?;
            }
        }
        tx.commit()?;
        Ok(entries.len())
    }

    pub fn anime_id_map_count(&self) -> usize {
        let conn = self.conn.lock();
        conn.query_row("SELECT COUNT(*) FROM anime_id_map", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0) as usize
    }

    pub fn anime_id_map_by_mal(&self, mal_id: i64) -> Option<AnimeIdMapEntry> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT map_key, kind, mal_id, anilist_id, kitsu_id, anidb_id, imdb_id, tmdb_id
             FROM anime_id_map WHERE mal_id = ?1 LIMIT 1",
            params![mal_id],
            |r| {
                Ok(AnimeIdMapEntry {
                    map_key: r.get(0)?,
                    kind: r.get(1)?,
                    mal_id: r.get(2)?,
                    anilist_id: r.get(3)?,
                    kitsu_id: r.get(4)?,
                    anidb_id: r.get(5)?,
                    imdb_id: r.get(6)?,
                    tmdb_id: r.get(7)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn upsert_provider_entry(&self, e: &ProviderEntryRow) {
        let conn = self.conn.lock();
        let _ = conn.execute(
            "INSERT INTO provider_entries(provider, provider_id, canonical_slug, title, cover,
                                          year, kind, episode_count, mal_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(provider, provider_id) DO UPDATE SET
                canonical_slug = excluded.canonical_slug,
                title = excluded.title,
                cover = excluded.cover,
                year = excluded.year,
                kind = excluded.kind,
                episode_count = excluded.episode_count,
                mal_id = excluded.mal_id,
                updated_at = excluded.updated_at",
            params![
                e.provider,
                e.provider_id,
                e.canonical_slug,
                e.title,
                e.cover,
                e.year,
                e.kind,
                e.episode_count,
                e.mal_id,
                now_unix()
            ],
        );
    }

    pub fn clear_provider_entries_for_slug(&self, canonical_slug: &str) {
        let conn = self.conn.lock();
        let _ = conn.execute(
            "DELETE FROM provider_entries WHERE canonical_slug = ?1",
            params![canonical_slug],
        );
    }

    pub fn provider_entries_for_slug(&self, canonical_slug: &str) -> Vec<ProviderEntryRow> {
        let conn = self.conn.lock();
        let Ok(mut stmt) = conn.prepare(
            "SELECT provider, provider_id, canonical_slug, title, cover, year, kind,
                    episode_count, mal_id
             FROM provider_entries WHERE canonical_slug = ?1 ORDER BY provider",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![canonical_slug], |r| {
            Ok(ProviderEntryRow {
                provider: r.get(0)?,
                provider_id: r.get(1)?,
                canonical_slug: r.get(2)?,
                title: r.get(3)?,
                cover: r.get(4)?,
                year: r.get(5)?,
                kind: r.get(6)?,
                episode_count: r.get(7)?,
                mal_id: r.get(8)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheTable {
    Metadata,
    Catalog,
}

fn map_state_row(r: &rusqlite::Row<'_>) -> Result<AnimeStateRow> {
    Ok(AnimeStateRow {
        anime_id: r.get(0)?,
        slug: r.get(1)?,
        title: r.get(2)?,
        cover: r.get(3)?,
        kind: r.get(4)?,
        year: r.get(5)?,
        last_episode: r.get(6)?,
        last_episode_title: r.get(7)?,
        episode_count: r.get(8)?,
        completed: r.get::<_, i64>(9)? != 0,
        updated_at: r.get(10)?,
    })
}
/// Finalizado = todos los episodios disponibles vistos.
fn update_completed(tx: &rusqlite::Transaction<'_>, anime_id: i64) -> Result<()> {
    let episode_count: i32 = tx.query_row(
        "SELECT episode_count FROM anime_state WHERE anime_id = ?1",
        params![anime_id],
        |r| r.get(0),
    )?;
    let watched_count: i32 = tx.query_row(
        "SELECT COUNT(*) FROM episode_progress WHERE anime_id = ?1 AND watched = 1",
        params![anime_id],
        |r| r.get(0),
    )?;
    let completed = episode_count > 0 && watched_count >= episode_count;
    tx.execute(
        "UPDATE anime_state SET completed = ?2 WHERE anime_id = ?1",
        params![anime_id, completed as i64],
    )?;
    Ok(())
}

fn map_progress_row(r: &rusqlite::Row<'_>) -> Result<EpisodeProgressRow> {
    Ok(EpisodeProgressRow {
        anime_id: r.get(0)?,
        episode: r.get(1)?,
        position: r.get(2)?,
        duration: r.get(3)?,
        watched: r.get::<_, i64>(4)? != 0,
        episode_title: r.get(5)?,
        thumbnail: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(
        anime_id: i64,
        ep: i32,
        pos: f64,
        dur: f64,
        watched: Option<bool>,
        count: i32,
    ) -> ProgressUpdate {
        ProgressUpdate {
            anime_id,
            slug: format!("anime-{anime_id}"),
            title: format!("Anime {anime_id}"),
            cover: "https://cdn.example/cover.jpg".into(),
            kind: "TV Anime".into(),
            year: Some(2024),
            episode: ep,
            episode_title: Some(format!("Episodio {ep}")),
            thumbnail: format!("https://cdn.example/{ep}.jpg"),
            position: pos,
            duration: dur,
            watched,
            episode_count: count,
        }
    }

    #[test]
    fn favoritos_alternan_y_persisten() {
        let db = Database::open_in_memory().unwrap();
        let fav = Favorite {
            anime_id: 190,
            slug: "naruto".into(),
            title: "Naruto".into(),
            cover: "c".into(),
            kind: "TV Anime".into(),
            synopsis: "s".into(),
            year: Some(2002),
            added_at: 0,
        };
        assert!(!db.is_favorite(190));
        assert!(db.toggle_favorite(&fav).unwrap());
        assert!(db.is_favorite(190));
        assert_eq!(db.favorites().len(), 1);
        assert_eq!(db.favorites()[0].slug, "naruto");
        assert!(!db.toggle_favorite(&fav).unwrap());
        assert!(db.favorites().is_empty());
    }

    #[test]
    fn progreso_se_conserva_y_actualiza() {
        let db = Database::open_in_memory().unwrap();
        db.save_progress(&update(10, 1, 120.0, 1440.0, None, 12))
            .unwrap();
        let p = db.episode_progress(10, 1).unwrap();
        assert_eq!(p.position, 120.0);
        assert!(!p.watched);
        db.save_progress(&update(10, 1, 300.0, 1440.0, None, 12))
            .unwrap();
        let p = db.episode_progress(10, 1).unwrap();
        assert_eq!(p.position, 300.0);
        // Un valor menor nunca borra que el episodio ya estaba visto.
        db.save_progress(&update(10, 1, 700.0, 1440.0, Some(true), 12))
            .unwrap();
        db.save_progress(&update(10, 1, 5.0, 1440.0, None, 12))
            .unwrap();
        let p = db.episode_progress(10, 1).unwrap();
        assert!(p.watched);
        assert_eq!(p.position, 5.0);
    }

    #[test]
    fn continuar_viendo_excluye_vistos_y_finalizados() {
        let db = Database::open_in_memory().unwrap();
        db.save_progress(&update(1, 1, 200.0, 1400.0, None, 2))
            .unwrap();
        db.save_progress(&update(2, 1, 200.0, 1400.0, Some(true), 2))
            .unwrap();
        db.save_progress(&update(3, 2, 100.0, 1400.0, None, 2))
            .unwrap();
        let list = db.continue_watching();
        assert_eq!(list.len(), 2);
        // El más reciente aparece primero (anime 3, episodio 2).
        assert_eq!(list[0].state.anime_id, 3);
        assert_eq!(list[0].episode, 2);
        assert_eq!(list[1].state.anime_id, 1);
        assert_eq!(list[1].episode, 1);
        assert_eq!(list[1].position, 200.0);
    }

    #[test]
    fn completado_cuando_todos_los_episodios_estan_vistos() {
        let db = Database::open_in_memory().unwrap();
        db.save_progress(&update(5, 1, 1400.0, 1400.0, Some(true), 2))
            .unwrap();
        assert!(!db.anime_state(5).unwrap().completed);
        db.save_progress(&update(5, 2, 1400.0, 1400.0, Some(true), 2))
            .unwrap();
        let st = db.anime_state(5).unwrap();
        assert!(st.completed);
        assert!(db.continue_watching().is_empty());
    }

    #[test]
    fn configuracion_y_cache() {
        let db = Database::open_in_memory().unwrap();
        let mut cfg = db.load_config();
        cfg.volume = 55.0;
        cfg.autoplay_next = false;
        db.save_config(&cfg).unwrap();
        let loaded = db.load_config();
        assert_eq!(loaded.volume, 55.0);
        assert!(!loaded.autoplay_next);

        db.cache_put(CacheTable::Metadata, "mal:20", "{\"x\":1}")
            .unwrap();
        assert_eq!(
            db.cache_get(CacheTable::Metadata, "mal:20", Some(60))
                .as_deref(),
            Some("{\"x\":1}")
        );
        assert!(db
            .cache_get(CacheTable::Metadata, "mal:20", Some(-1))
            .is_none());
        db.clear_response_cache().unwrap();
        assert!(db.cache_get(CacheTable::Metadata, "mal:20", None).is_none());
    }

    #[test]
    fn enlaces_entre_proveedores() {
        let db = Database::open_in_memory().unwrap();
        db.link_put(20, "naruto", Some(190), "Naruto").unwrap();
        assert_eq!(db.link_get_by_mal(20).as_deref(), Some("naruto"));
        assert_eq!(db.link_get_by_slug("naruto"), Some(20));
        let map = db.links_by_mal(&[20, 21]);
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn cache_de_aniskip_persiste_y_respeta_ttl() {
        let db = Database::open_in_memory().unwrap();
        db.skip_cache_put(
            "v2:52991:1:1559",
            r#"[{"kind":"opening","start":3.2,"end":93.2}]"#,
        )
        .unwrap();
        assert!(db.skip_cache_get("v2:52991:1:1559", Some(60)).is_some());
        assert!(db.skip_cache_get("v2:52991:1:1559", Some(-1)).is_none());
        db.skip_rules_put(16498, r#"[{"from_start":26}]"#).unwrap();
        assert_eq!(
            db.skip_rules_get(16498, Some(60)).as_deref(),
            Some(r#"[{"from_start":26}]"#)
        );
        db.clear_response_cache().unwrap();
        assert!(db.skip_cache_get("v2:52991:1:1559", None).is_none());
        assert!(db.skip_rules_get(16498, None).is_none());
    }

    #[test]
    fn estadisticas_de_servidores_se_acumulan() {
        let db = Database::open_in_memory().unwrap();
        db.record_server_attempt("animeav1", "MP4Upload");
        db.record_server_success("animeav1", "MP4Upload", Some(1200), None, Some("1080p"));
        db.record_server_success("animeav1", "MP4Upload", Some(1800), None, Some("720p"));
        db.record_server_error("animeav1", "MP4Upload");
        db.record_server_interruption("animeav1", "MP4Upload", Some(500));
        let rows = db.server_stats();
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.provider, "animeav1");
        assert_eq!(r.server, "MP4Upload");
        assert_eq!(r.attempts, 1);
        assert_eq!(r.successes, 2);
        assert_eq!(r.errors, 1);
        assert_eq!(r.interruptions, 1);
        assert_eq!(r.avg_startup_ms, Some(1500.0));
        assert_eq!(r.avg_buffering_ms, Some(500.0));
        assert_eq!(r.resolutions, vec!["1080p".to_string(), "720p".to_string()]);
        assert!(r.last_success_at.is_some());
        assert!(r.last_error_at.is_some());
    }

    #[test]
    fn mapa_de_ids_y_entradas_externas_persisten() {
        let db = Database::open_in_memory().unwrap();
        let entries = vec![
            AnimeIdMapEntry {
                map_key: "mal:52991".into(),
                kind: "TV".into(),
                mal_id: Some(52991),
                anilist_id: Some(154587),
                kitsu_id: Some(46474),
                anidb_id: Some(17583),
                imdb_id: Some("tt28290201".into()),
                tmdb_id: Some(209867),
            },
            AnimeIdMapEntry {
                map_key: "mal:20".into(),
                kind: "TV".into(),
                mal_id: Some(20),
                anilist_id: Some(20),
                kitsu_id: None,
                anidb_id: None,
                imdb_id: None,
                tmdb_id: None,
            },
        ];
        assert_eq!(db.replace_anime_id_map(&entries).unwrap(), 2);
        assert_eq!(db.anime_id_map_count(), 2);
        let found = db.anime_id_map_by_mal(52991).unwrap();
        assert_eq!(found.anilist_id, Some(154587));
        assert_eq!(found.imdb_id.as_deref(), Some("tt28290201"));

        let row = ProviderEntryRow {
            provider: "tioanime".into(),
            provider_id: "sousou-no-frieren".into(),
            canonical_slug: "tioanime:sousou-no-frieren".into(),
            title: "Sousou no Frieren".into(),
            cover: "https://tioanime.com/portada.jpg".into(),
            year: Some(2023),
            kind: "TV Anime".into(),
            episode_count: 28,
            mal_id: Some(52991),
        };
        db.upsert_provider_entry(&row);
        let rows = db.provider_entries_for_slug("tioanime:sousou-no-frieren");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].year, Some(2023));
        assert_eq!(rows[0].mal_id, Some(52991));
    }

    #[test]
    fn migracion_v3_crea_copia_de_respaldo_antes_de_migrar() {
        let dir = std::env::temp_dir().join(format!("koma-mig-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("respaldo.db");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(dir.join("respaldo.db.bak-v2"));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(migrations::MIGRATIONS[0].1).unwrap();
            conn.execute_batch(migrations::MIGRATIONS[1].1).unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
            conn.execute(
                "INSERT INTO settings(key, value, updated_at) VALUES ('clave', 'valor', 0)",
                [],
            )
            .unwrap();
        }
        let db = Database::open(&path).unwrap();
        let backup = dir.join("respaldo.db.bak-v2");
        assert!(backup.exists(), "debe existir la copia de respaldo v2");
        assert_eq!(db.get_setting("clave").as_deref(), Some("valor"));
        assert_eq!(db.server_stats().len(), 0);
        assert_eq!(db.anime_id_map_count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migraciones_son_idempotentes() {
        // Abrir dos veces la misma base no debe fallar ni perder datos.
        let dir = std::env::temp_dir().join(format!("koma-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("m.db");
        let _ = std::fs::remove_file(&path);
        {
            let db = Database::open(&path).unwrap();
            db.skip_cache_put("k", "v").unwrap();
        }
        {
            let db = Database::open(&path).unwrap();
            assert_eq!(db.skip_cache_get("k", None).as_deref(), Some("v"));
        }
        let _ = std::fs::remove_file(&path);
    }

    fn mark_ctx(anime_id: i64, count: i32) -> AnimeMarkContext {
        AnimeMarkContext {
            anime_id,
            slug: format!("anime-{anime_id}"),
            title: format!("Anime {anime_id}"),
            cover: "https://cdn.example/cover.jpg".into(),
            kind: "TV Anime".into(),
            year: Some(2024),
            episode_count: count,
        }
    }

    fn mark(ep: i32, dur: f64) -> EpisodeMark {
        EpisodeMark {
            episode: ep,
            title: Some(format!("Episodio {ep}")),
            thumbnail: format!("https://cdn.example/{ep}.jpg"),
            duration: dur,
        }
    }

    #[test]
    fn marcar_episodios_como_vistos_actualiza_estado_y_finalizados() {
        let db = Database::open_in_memory().unwrap();
        let ctx = mark_ctx(50, 3);
        // Episodio 1 con progreso parcial (no visto).
        db.save_progress(&update(50, 1, 100.0, 1400.0, None, 3))
            .unwrap();

        // Marcar el episodio 2 como visto: sigue en progreso y avanza last_episode.
        db.set_episodes_watched(&ctx, &[mark(2, 1400.0)], true)
            .unwrap();
        let p2 = db.episode_progress(50, 2).unwrap();
        assert!(p2.watched);
        assert_eq!(p2.position, 1400.0);
        let state = db.anime_state(50).unwrap();
        assert_eq!(state.last_episode, Some(2));
        assert!(!state.completed);
        let in_progress: Vec<i64> = db
            .anime_states()
            .into_iter()
            .filter(|s| !s.completed && s.last_episode.is_some())
            .map(|s| s.anime_id)
            .collect();
        assert_eq!(in_progress, vec![50]);

        // Marcar los episodios restantes (1 y 3): finalizado y fuera de «Continuar viendo».
        db.set_episodes_watched(&ctx, &[mark(1, 1400.0), mark(3, 1400.0)], true)
            .unwrap();
        let state = db.anime_state(50).unwrap();
        assert_eq!(state.last_episode, Some(3));
        assert!(state.completed);
        assert!(db.continue_watching().is_empty());

        // Desmarcar el episodio 3: vuelve a «En progreso» y last_episode pasa al 2 (visto).
        db.set_episodes_watched(&ctx, &[mark(3, 1400.0)], false)
            .unwrap();
        let p3 = db.episode_progress(50, 3).unwrap();
        assert!(!p3.watched);
        assert_eq!(p3.position, 0.0);
        let state = db.anime_state(50).unwrap();
        assert!(!state.completed);
        assert_eq!(state.last_episode, Some(2));

        // Desmarcar la temporada completa: sin actividad, last_episode vuelve a NULL.
        db.set_episodes_watched(&ctx, &[mark(1, 1400.0), mark(2, 1400.0)], false)
            .unwrap();
        let state = db.anime_state(50).unwrap();
        assert_eq!(state.last_episode, None);
        assert!(!state.completed);
        assert!(db
            .anime_states()
            .iter()
            .all(|s| s.last_episode.is_none() && !s.completed));
    }

    #[test]
    fn marcar_visto_sin_estado_previo_crea_el_estado_del_anime() {
        let db = Database::open_in_memory().unwrap();
        let ctx = mark_ctx(77, 2);
        db.set_episodes_watched(&ctx, &[mark(1, 0.0)], true)
            .unwrap();
        let state = db.anime_state(77).unwrap();
        assert_eq!(state.slug, "anime-77");
        assert_eq!(state.episode_count, 2);
        assert_eq!(state.last_episode, Some(1));
        assert!(!state.completed);
        assert!(db.episode_progress(77, 1).unwrap().watched);

        // Marcar el resto completa el anime.
        db.set_episodes_watched(&ctx, &[mark(2, 0.0)], true)
            .unwrap();
        assert!(db.anime_state(77).unwrap().completed);
    }

    #[test]
    fn quitar_progreso_elimina_el_anime_de_en_progreso_y_finalizados() {
        let db = Database::open_in_memory().unwrap();
        // Anime 1 en progreso, anime 2 finalizado, anime 3 con favorito pero sin progreso.
        db.save_progress(&update(1, 1, 200.0, 1400.0, None, 4))
            .unwrap();
        db.set_episodes_watched(&mark_ctx(2, 1), &[mark(1, 1400.0)], true)
            .unwrap();
        let fav = Favorite {
            anime_id: 3,
            slug: "anime-3".into(),
            title: "Anime 3".into(),
            cover: String::new(),
            kind: String::new(),
            synopsis: String::new(),
            year: None,
            added_at: 0,
        };
        db.toggle_favorite(&fav).unwrap();

        db.remove_anime_progress(1).unwrap();
        assert!(db.anime_state(1).is_none());
        assert!(db.episode_progress(1, 1).is_none());
        assert!(db.continue_watching().is_empty());

        db.remove_anime_progress(2).unwrap();
        assert!(db.anime_state(2).is_none());
        assert!(db.anime_states().is_empty());

        // Un anime sin progreso no se ve afectado y los favoritos nunca se tocan.
        db.remove_anime_progress(3).unwrap();
        assert!(db.is_favorite(3));
        assert!(db.favorites().len() == 1);
    }
}
