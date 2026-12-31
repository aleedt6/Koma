//! Migraciones versionadas y aditivas mediante `PRAGMA user_version`.
//! Actualizar el catálogo o el esquema nunca elimina el progreso personal.

use rusqlite::{Connection, Result};

pub const MIGRATIONS: &[(i32, &str)] = &[
    (
        1,
        r#"
CREATE TABLE IF NOT EXISTS migrations (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS favorites (
    anime_id INTEGER PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    cover TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT '',
    synopsis TEXT NOT NULL DEFAULT '',
    year INTEGER,
    added_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS anime_state (
    anime_id INTEGER PRIMARY KEY,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    cover TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT '',
    year INTEGER,
    last_episode INTEGER,
    last_episode_title TEXT,
    episode_count INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS episode_progress (
    anime_id INTEGER NOT NULL,
    episode INTEGER NOT NULL,
    position REAL NOT NULL DEFAULT 0,
    duration REAL NOT NULL DEFAULT 0,
    watched INTEGER NOT NULL DEFAULT 0,
    episode_title TEXT,
    thumbnail TEXT,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (anime_id, episode)
);

CREATE TABLE IF NOT EXISTS metadata_cache (
    key TEXT PRIMARY KEY,
    payload TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS catalog_cache (
    key TEXT PRIMARY KEY,
    payload TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS provider_links (
    mal_id INTEGER PRIMARY KEY,
    slug TEXT NOT NULL,
    animeav1_id INTEGER,
    title TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_provider_links_slug ON provider_links(slug);
CREATE INDEX IF NOT EXISTS idx_episode_progress_anime ON episode_progress(anime_id);
"#,
    ),
    (
        2,
        r#"
CREATE TABLE IF NOT EXISTS skip_times (
    cache_key TEXT PRIMARY KEY,
    payload TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS skip_rules (
    mal_id INTEGER PRIMARY KEY,
    payload TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
"#,
    ),
];

pub fn apply(conn: &mut Connection) -> Result<()> {
    let current: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (version, sql) in MIGRATIONS {
        if *version > current {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
            tx.execute(
                "INSERT INTO migrations(version, applied_at) VALUES (?1, strftime('%s','now'))",
                [version],
            )
            .ok();
            tx.commit()?;
        }
    }
    Ok(())
}
